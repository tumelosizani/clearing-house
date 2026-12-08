use std::collections::{HashMap, hash_map::Entry};

use rust_decimal::Decimal;
use thiserror::Error;

use crate::{Currency, EndToEndId, ParticipantId, SettlementState, SwitchError};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PaymentKey {
    pub debtor: ParticipantId,
    pub end_to_end_id: EndToEndId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentInstruction {
    pub key: PaymentKey,
    pub creditor: ParticipantId,
    pub currency: Currency,
    pub amount: Decimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    CreditorRejected,
    Timeout,
    InsufficientLiquidity,
}

impl Rejection {
    pub fn iso_reason_code(self) -> Option<&'static str> {
        match self {
            Self::CreditorRejected => None,
            Self::Timeout => Some(SwitchError::Timeout.iso_reason_code()),
            Self::InsufficientLiquidity => {
                Some(SwitchError::InsufficientLiquidity.iso_reason_code())
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payment {
    pub instruction: PaymentInstruction,
    pub settlement_debtor: ParticipantId,
    pub settlement_creditor: ParticipantId,
    pub state: SettlementState,
    pub rejection: Option<Rejection>,
    pub return_reason: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Balance {
    pub available: Decimal,
    pub reserved: Decimal,
}

impl PaymentInstruction {
    pub fn validate(&self) -> Result<(), ClearingError> {
        if self.amount <= Decimal::ZERO {
            return Err(ClearingError::InvalidAmount);
        }
        if self.key.debtor == self.creditor {
            return Err(ClearingError::SameParticipant);
        }
        Ok(())
    }
}

impl Balance {
    pub fn reserve(self, amount: Decimal) -> Result<Self, ClearingError> {
        if self.available < amount {
            return Err(SwitchError::InsufficientLiquidity.into());
        }
        Ok(Self {
            available: add_exact(self.available, -amount)?,
            reserved: add_exact(self.reserved, amount)?,
        })
    }

    pub fn consume(self, amount: Decimal) -> Result<Self, ClearingError> {
        if self.reserved < amount {
            return Err(ClearingError::BalanceOutOfRange);
        }
        Ok(Self {
            reserved: add_exact(self.reserved, -amount)?,
            ..self
        })
    }

    pub fn credit(self, amount: Decimal) -> Result<Self, ClearingError> {
        let available = add_exact(self.available, amount)?;
        add_exact(available, self.reserved)?;
        Ok(Self { available, ..self })
    }

    pub fn debit(self, amount: Decimal) -> Result<Self, ClearingError> {
        if self.available < amount {
            return Err(SwitchError::InsufficientLiquidity.into());
        }
        Ok(Self {
            available: add_exact(self.available, -amount)?,
            ..self
        })
    }
}

#[derive(Debug, Error)]
pub enum ClearingError {
    #[error(transparent)]
    Scheme(#[from] SwitchError),
    #[error("payment amount must be positive and opening balance must be nonnegative")]
    InvalidAmount,
    #[error("debtor and creditor must be distinct participants")]
    SameParticipant,
    #[error("participant has no position in the payment currency")]
    UnknownPosition,
    #[error("participant already has a position in this currency")]
    DuplicatePosition,
    #[error("unknown payment")]
    UnknownPayment,
    #[error("payment cannot transition from {0:?}")]
    InvalidState(SettlementState),
    #[error("balance cannot be represented exactly")]
    BalanceOutOfRange,
}

type Position = (ParticipantId, Currency);

#[derive(Debug, Default)]
pub struct ClearingHouse {
    balances: HashMap<Position, Balance>,
    payments: HashMap<PaymentKey, Payment>,
}

impl ClearingHouse {
    pub fn open_position(
        &mut self,
        participant: ParticipantId,
        currency: Currency,
        available: Decimal,
    ) -> Result<(), ClearingError> {
        if available < Decimal::ZERO {
            return Err(ClearingError::InvalidAmount);
        }

        let Entry::Vacant(position) = self.balances.entry((participant, currency)) else {
            return Err(ClearingError::DuplicatePosition);
        };
        position.insert(Balance {
            available,
            reserved: Decimal::ZERO,
        });
        Ok(())
    }

    pub fn balance(&self, participant: &ParticipantId, currency: &Currency) -> Option<Balance> {
        self.balances
            .get(&(participant.clone(), currency.clone()))
            .copied()
    }

    pub fn payment(&self, key: &PaymentKey) -> Option<&Payment> {
        self.payments.get(key)
    }

    pub fn submit(&mut self, instruction: PaymentInstruction) -> Result<(), ClearingError> {
        let settlement_debtor = instruction.key.debtor.clone();
        let settlement_creditor = instruction.creditor.clone();
        self.submit_with_settlement(instruction, settlement_debtor, settlement_creditor)
    }

    pub fn submit_with_settlement(
        &mut self,
        instruction: PaymentInstruction,
        settlement_debtor: ParticipantId,
        settlement_creditor: ParticipantId,
    ) -> Result<(), ClearingError> {
        let key = &instruction.key;
        if self.payments.contains_key(key) {
            return Err(SwitchError::DuplicateTransaction(key.end_to_end_id.0.clone()).into());
        }
        instruction.validate()?;
        let currency = &instruction.currency;
        self.balance(&settlement_creditor, currency)
            .ok_or(ClearingError::UnknownPosition)?;
        let debtor_pos = (settlement_debtor.clone(), currency.clone());
        let balance = self
            .balances
            .get_mut(&debtor_pos)
            .ok_or(ClearingError::UnknownPosition)?;
        *balance = balance.reserve(instruction.amount)?;
        self.payments.insert(
            key.clone(),
            Payment {
                instruction,
                settlement_debtor,
                settlement_creditor,
                state: SettlementState::Reserved,
                rejection: None,
                return_reason: None,
            },
        );
        Ok(())
    }

    pub fn accept(&mut self, key: &PaymentKey) -> Result<(), ClearingError> {
        self.finish(key, None)
    }

    pub fn reject(&mut self, key: &PaymentKey) -> Result<(), ClearingError> {
        self.finish(key, Some(Rejection::CreditorRejected))
    }

    pub fn timeout(&mut self, key: &PaymentKey) -> Result<(), ClearingError> {
        self.finish(key, Some(Rejection::Timeout))
    }

    pub fn return_payment(
        &mut self,
        key: &PaymentKey,
        amount: Decimal,
        reason: Option<String>,
    ) -> Result<(), ClearingError> {
        let payment = self
            .payments
            .get_mut(key)
            .ok_or(ClearingError::UnknownPayment)?;
        if payment.state != SettlementState::Settled {
            return Err(ClearingError::InvalidState(payment.state));
        }

        let instruction = &payment.instruction;
        if amount <= Decimal::ZERO || amount != instruction.amount {
            return Err(ClearingError::InvalidAmount);
        }

        let creditor = (
            payment.settlement_creditor.clone(),
            instruction.currency.clone(),
        );
        let debtor = (
            payment.settlement_debtor.clone(),
            instruction.currency.clone(),
        );
        if debtor == creditor {
            let debited = self.balances[&creditor].debit(amount)?;
            let restored = debited.credit(amount)?;
            self.balances.insert(creditor, restored);
        } else {
            let credit = self.balances[&creditor].debit(amount)?;
            let debit = self.balances[&debtor].credit(amount)?;
            self.balances.insert(creditor, credit);
            self.balances.insert(debtor, debit);
        }
        payment.state = SettlementState::Returned;
        payment.return_reason = reason;
        Ok(())
    }

    pub(crate) fn apply_net_delta(
        &mut self,
        participant: &ParticipantId,
        currency: &Currency,
        net_delta: Decimal,
    ) -> Result<(), ClearingError> {
        let key = (participant.clone(), currency.clone());
        let current = self
            .balances
            .get(&key)
            .copied()
            .ok_or(ClearingError::UnknownPosition)?;
        let updated = if net_delta >= Decimal::ZERO {
            current.credit(net_delta)?
        } else {
            current.debit(net_delta.abs())?
        };
        self.balances.insert(key, updated);
        Ok(())
    }

    fn finish(
        &mut self,
        key: &PaymentKey,
        rejection: Option<Rejection>,
    ) -> Result<(), ClearingError> {
        let payment = self
            .payments
            .get_mut(key)
            .ok_or(ClearingError::UnknownPayment)?;
        if payment.state != SettlementState::Reserved {
            return Err(ClearingError::InvalidState(payment.state));
        }

        let instruction = &payment.instruction;
        let amount = instruction.amount;
        let debtor = (
            payment.settlement_debtor.clone(),
            instruction.currency.clone(),
        );
        let creditor = (
            payment.settlement_creditor.clone(),
            instruction.currency.clone(),
        );
        let debit = self.balances[&debtor].consume(amount)?;
        if rejection.is_some() {
            let refunded = debit.credit(amount)?;
            self.balances.insert(debtor, refunded);
            payment.state = SettlementState::Rejected;
        } else if debtor == creditor {
            let settled = debit.credit(amount)?;
            self.balances.insert(debtor, settled);
            payment.state = SettlementState::Settled;
        } else {
            let credit = self.balances[&creditor].credit(amount)?;
            self.balances.insert(creditor, credit);
            self.balances.insert(debtor, debit);
            payment.state = SettlementState::Settled;
        }
        payment.rejection = rejection;
        Ok(())
    }
}

fn add_exact(balance: Decimal, change: Decimal) -> Result<Decimal, ClearingError> {
    let updated = balance
        .checked_add(change)
        .ok_or(ClearingError::BalanceOutOfRange)?;
    // Decimal can round when aligning scales at the limit of its precision.
    if updated.checked_sub(balance) != Some(change) || updated.checked_sub(change) != Some(balance)
    {
        return Err(ClearingError::BalanceOutOfRange);
    }
    Ok(updated)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (ClearingHouse, PaymentInstruction) {
        let debtor = ParticipantId::new("BANKUS33").unwrap();
        let creditor = ParticipantId::new("BANKGB2L").unwrap();
        let currency = Currency("USD".into());
        let mut house = ClearingHouse::default();
        house
            .open_position(debtor.clone(), currency.clone(), 100.into())
            .unwrap();
        house
            .open_position(creditor.clone(), currency.clone(), 20.into())
            .unwrap();
        let payment = PaymentInstruction {
            key: PaymentKey {
                debtor,
                end_to_end_id: EndToEndId("PAY-1".into()),
            },
            creditor,
            currency,
            amount: Decimal::new(3025, 2),
        };
        (house, payment)
    }

    fn assert_balances(
        house: &ClearingHouse,
        payment: &PaymentInstruction,
        expected: [Decimal; 3],
    ) {
        let debtor = house
            .balance(&payment.key.debtor, &payment.currency)
            .unwrap();
        let creditor = house.balance(&payment.creditor, &payment.currency).unwrap();
        assert_eq!(
            [debtor.available, debtor.reserved, creditor.available],
            expected
        );
        assert_eq!(creditor.reserved, Decimal::ZERO);
        assert_eq!(
            debtor.available + debtor.reserved + creditor.available,
            120.into()
        );
    }

    #[test]
    fn reserves_and_settles_exactly_once() {
        let (mut house, payment) = fixture();
        let key = &payment.key;
        house.submit(payment.clone()).unwrap();
        assert_eq!(house.payment(key).unwrap().state, SettlementState::Reserved);
        assert_balances(
            &house,
            &payment,
            [Decimal::new(6975, 2), payment.amount, 20.into()],
        );
        assert!(matches!(
            house.submit(payment.clone()),
            Err(ClearingError::Scheme(SwitchError::DuplicateTransaction(_)))
        ));

        house.accept(key).unwrap();
        assert_eq!(house.payment(key).unwrap().state, SettlementState::Settled);
        assert!(matches!(
            house.accept(key),
            Err(ClearingError::InvalidState(SettlementState::Settled))
        ));
        assert!(house.timeout(key).is_err());
        assert!(house.reject(key).is_err());
        assert_balances(
            &house,
            &payment,
            [Decimal::new(6975, 2), Decimal::ZERO, Decimal::new(5025, 2)],
        );
    }

    #[test]
    fn releases_reservation_on_rejection_or_timeout() {
        for reason in [Rejection::CreditorRejected, Rejection::Timeout] {
            let (mut house, payment) = fixture();
            let key = &payment.key;
            house.submit(payment.clone()).unwrap();
            match reason {
                Rejection::CreditorRejected => house.reject(key).unwrap(),
                Rejection::Timeout => house.timeout(key).unwrap(),
                Rejection::InsufficientLiquidity => unreachable!(),
            }
            let stored = house.payment(key).unwrap();
            assert_eq!(stored.state, SettlementState::Rejected);
            assert_eq!(stored.rejection, Some(reason));
            if reason == Rejection::Timeout {
                assert_eq!(stored.rejection.unwrap().iso_reason_code(), Some("AB05"));
            }
            assert!(house.accept(key).is_err());
            assert_balances(&house, &payment, [100.into(), Decimal::ZERO, 20.into()]);
        }
    }

    #[test]
    fn invalid_submissions_leave_positions_and_payment_store_unchanged() {
        let (mut house, payment) = fixture();
        let mut invalid = payment.clone();
        invalid.amount = 101.into();
        assert!(matches!(
            house.submit(invalid.clone()),
            Err(ClearingError::Scheme(SwitchError::InsufficientLiquidity))
        ));
        invalid.amount = Decimal::ZERO;
        assert!(matches!(
            house.submit(invalid),
            Err(ClearingError::InvalidAmount)
        ));
        let mut invalid = payment.clone();
        invalid.currency = Currency("EUR".into());
        assert!(matches!(
            house.submit(invalid),
            Err(ClearingError::UnknownPosition)
        ));
        assert!(matches!(
            house.accept(&payment.key),
            Err(ClearingError::UnknownPayment)
        ));
        assert!(house.payment(&payment.key).is_none());
        assert_balances(&house, &payment, [100.into(), Decimal::ZERO, 20.into()]);
    }

    #[test]
    fn failed_settlement_preserves_reservation_for_release() {
        let (_, payment) = fixture();
        let mut house = ClearingHouse::default();
        house
            .open_position(
                payment.key.debtor.clone(),
                payment.currency.clone(),
                100.into(),
            )
            .unwrap();
        house
            .open_position(
                payment.creditor.clone(),
                payment.currency.clone(),
                Decimal::MAX,
            )
            .unwrap();
        house.submit(payment.clone()).unwrap();
        let reserved = house
            .balance(&payment.key.debtor, &payment.currency)
            .unwrap();
        assert!(matches!(
            house.accept(&payment.key),
            Err(ClearingError::BalanceOutOfRange)
        ));
        assert_eq!(
            house.balance(&payment.key.debtor, &payment.currency),
            Some(reserved)
        );
        assert_eq!(
            house.payment(&payment.key).unwrap().state,
            SettlementState::Reserved
        );
        house.timeout(&payment.key).unwrap();
        assert_eq!(
            house
                .balance(&payment.key.debtor, &payment.currency)
                .unwrap()
                .available,
            100.into()
        );
    }

    #[test]
    fn returns_settled_payment_and_restores_debtor_balance() {
        let (mut house, payment) = fixture();
        house.submit(payment.clone()).unwrap();
        house.accept(&payment.key).unwrap();

        house
            .return_payment(&payment.key, payment.amount, Some("AC04".into()))
            .unwrap();

        let stored = house.payment(&payment.key).unwrap();
        assert_eq!(stored.state, SettlementState::Returned);
        assert_eq!(stored.return_reason.as_deref(), Some("AC04"));
        assert_eq!(
            house
                .balance(&payment.key.debtor, &payment.currency)
                .unwrap(),
            Balance {
                available: 100.into(),
                reserved: 0.into()
            }
        );
        assert_eq!(
            house.balance(&payment.creditor, &payment.currency).unwrap(),
            Balance {
                available: 20.into(),
                reserved: 0.into()
            }
        );
    }

    #[test]
    fn return_rejects_non_settled_or_mismatched_amount_or_insufficient_creditor_liquidity() {
        let (mut house, payment) = fixture();
        house.submit(payment.clone()).unwrap();

        // Cannot return while only reserved
        assert!(matches!(
            house.return_payment(&payment.key, payment.amount, None),
            Err(ClearingError::InvalidState(SettlementState::Reserved))
        ));

        house.accept(&payment.key).unwrap();

        // Amount mismatch rejected
        assert!(matches!(
            house.return_payment(&payment.key, 10.into(), None),
            Err(ClearingError::InvalidAmount)
        ));

        // Drain creditor available balance via a reverse payment so creditor has < 30
        let reverse = PaymentInstruction {
            key: PaymentKey {
                debtor: payment.creditor.clone(),
                end_to_end_id: EndToEndId("E2E-REV".into()),
            },
            creditor: payment.key.debtor.clone(),
            currency: payment.currency.clone(),
            amount: 40.into(),
        };
        house.submit(reverse.clone()).unwrap();
        house.accept(&reverse.key).unwrap();

        assert!(matches!(
            house.return_payment(&payment.key, payment.amount, Some("AC04".into())),
            Err(ClearingError::Scheme(SwitchError::InsufficientLiquidity))
        ));
    }

    #[test]
    fn sponsored_non_bank_settles_via_sponsor_and_supports_intra_sponsor_transfers() {
        let bank_a = ParticipantId::new("BANKUS33").unwrap();
        let sponsor_b = ParticipantId::new("BANKGB2L").unwrap();
        let wallet_1 = ParticipantId::new("WALLETZA1").unwrap();
        let wallet_2 = ParticipantId::new("WALLETZA2").unwrap();
        let usd = Currency("USD".into());

        let mut house = ClearingHouse::default();
        house
            .open_position(bank_a.clone(), usd.clone(), 500.into())
            .unwrap();
        house
            .open_position(sponsor_b.clone(), usd.clone(), 200.into())
            .unwrap();

        let p1 = PaymentInstruction {
            key: PaymentKey {
                debtor: bank_a.clone(),
                end_to_end_id: EndToEndId("SP-1".into()),
            },
            creditor: wallet_1.clone(),
            currency: usd.clone(),
            amount: 50.into(),
        };
        house
            .submit_with_settlement(p1.clone(), bank_a.clone(), sponsor_b.clone())
            .unwrap();
        house.accept(&p1.key).unwrap();
        assert_eq!(house.balance(&bank_a, &usd).unwrap().available, 450.into());
        assert_eq!(
            house.balance(&sponsor_b, &usd).unwrap().available,
            250.into()
        );

        let p2 = PaymentInstruction {
            key: PaymentKey {
                debtor: wallet_1,
                end_to_end_id: EndToEndId("SP-2".into()),
            },
            creditor: wallet_2,
            currency: usd.clone(),
            amount: 30.into(),
        };
        house
            .submit_with_settlement(p2.clone(), sponsor_b.clone(), sponsor_b.clone())
            .unwrap();
        assert_eq!(
            house.balance(&sponsor_b, &usd).unwrap().available,
            220.into()
        );
        assert_eq!(house.balance(&sponsor_b, &usd).unwrap().reserved, 30.into());
        house.accept(&p2.key).unwrap();
        assert_eq!(
            house.balance(&sponsor_b, &usd).unwrap().available,
            250.into()
        );
        assert_eq!(house.balance(&sponsor_b, &usd).unwrap().reserved, 0.into());
    }
}
