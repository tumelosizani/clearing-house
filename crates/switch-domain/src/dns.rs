use std::collections::HashMap;

use rust_decimal::Decimal;

use crate::{ClearingError, Currency, ParticipantId, PaymentInstruction, SwitchError};

/// Net multilateral position for one participant in a DNS batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetPosition {
    pub participant: ParticipantId,
    pub currency: Currency,
    pub net_delta: Decimal,
}

/// Deferred Net Settlement (DNS) batch accumulator.
#[derive(Debug, Default)]
pub struct DnsBatch {
    instructions: Vec<PaymentInstruction>,
}

impl DnsBatch {
    pub fn enqueue(&mut self, instruction: PaymentInstruction) -> Result<(), ClearingError> {
        instruction.validate()?;
        if let Some(first) = self.instructions.first()
            && first.currency != instruction.currency
        {
            return Err(ClearingError::InvalidAmount);
        }
        if self
            .instructions
            .iter()
            .any(|existing| existing.key == instruction.key)
        {
            return Err(SwitchError::DuplicateTransaction(instruction.key.end_to_end_id.0).into());
        }
        self.instructions.push(instruction);
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.instructions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.instructions.is_empty()
    }

    /// Computes multilateral net obligations per participant.
    /// The sum of all `net_delta` values is guaranteed to equal zero.
    pub fn net_positions(&self) -> Vec<NetPosition> {
        let mut nets: HashMap<(ParticipantId, Currency), Decimal> = HashMap::new();
        for instr in &self.instructions {
            *nets
                .entry((instr.key.debtor.clone(), instr.currency.clone()))
                .or_insert(Decimal::ZERO) -= instr.amount;
            *nets
                .entry((instr.creditor.clone(), instr.currency.clone()))
                .or_insert(Decimal::ZERO) += instr.amount;
        }
        let mut out: Vec<NetPosition> = nets
            .into_iter()
            .map(|((participant, currency), net_delta)| NetPosition {
                participant,
                currency,
                net_delta,
            })
            .collect();
        out.sort_by(|a, b| a.participant.as_str().cmp(b.participant.as_str()));
        out
    }

    /// Settles the netted batch against a [`crate::ClearingHouse`] atomically.
    pub fn settle(
        self,
        house: &mut crate::ClearingHouse,
    ) -> Result<Vec<NetPosition>, ClearingError> {
        let positions = self.net_positions();
        // Pre-flight all positions and net-debit liquidity before mutating balances.
        for pos in &positions {
            let bal = house
                .balance(&pos.participant, &pos.currency)
                .ok_or(ClearingError::UnknownPosition)?;
            if pos.net_delta < Decimal::ZERO && bal.available < pos.net_delta.abs() {
                return Err(SwitchError::InsufficientLiquidity.into());
            }
        }
        for pos in &positions {
            house.apply_net_delta(&pos.participant, &pos.currency, pos.net_delta)?;
        }
        Ok(positions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ClearingHouse, EndToEndId, PaymentKey};

    #[test]
    fn dns_batch_nets_offsetting_transfers_and_settles() {
        let a = ParticipantId::new("BANKUS33").unwrap();
        let b = ParticipantId::new("BANKGB2L").unwrap();
        let usd = Currency("USD".into());

        let mut house = ClearingHouse::default();
        house
            .open_position(a.clone(), usd.clone(), 100.into())
            .unwrap();
        house
            .open_position(b.clone(), usd.clone(), 100.into())
            .unwrap();

        let mut batch = DnsBatch::default();
        // A -> B: 80, B -> A: 50 => Net A: -30, Net B: +30
        batch
            .enqueue(PaymentInstruction {
                key: PaymentKey {
                    debtor: a.clone(),
                    end_to_end_id: EndToEndId("DNS-1".into()),
                },
                creditor: b.clone(),
                currency: usd.clone(),
                amount: 80.into(),
            })
            .unwrap();
        batch
            .enqueue(PaymentInstruction {
                key: PaymentKey {
                    debtor: b.clone(),
                    end_to_end_id: EndToEndId("DNS-2".into()),
                },
                creditor: a.clone(),
                currency: usd.clone(),
                amount: 50.into(),
            })
            .unwrap();

        let settled = batch.settle(&mut house).unwrap();
        assert_eq!(settled.len(), 2);
        assert_eq!(house.balance(&a, &usd).unwrap().available, 70.into());
        assert_eq!(house.balance(&b, &usd).unwrap().available, 130.into());
    }

    #[test]
    fn dns_batch_rejects_net_debit_exceeding_liquidity_without_partial_mutation() {
        let a = ParticipantId::new("BANKUS33").unwrap();
        let b = ParticipantId::new("BANKGB2L").unwrap();
        let usd = Currency("USD".into());

        let mut house = ClearingHouse::default();
        house
            .open_position(a.clone(), usd.clone(), 20.into())
            .unwrap();
        house
            .open_position(b.clone(), usd.clone(), 100.into())
            .unwrap();

        let mut batch = DnsBatch::default();
        batch
            .enqueue(PaymentInstruction {
                key: PaymentKey {
                    debtor: a.clone(),
                    end_to_end_id: EndToEndId("DNS-OVER".into()),
                },
                creditor: b.clone(),
                currency: usd.clone(),
                amount: 50.into(),
            })
            .unwrap();

        assert!(matches!(
            batch.settle(&mut house),
            Err(ClearingError::Scheme(SwitchError::InsufficientLiquidity))
        ));
        assert_eq!(house.balance(&a, &usd).unwrap().available, 20.into());
        assert_eq!(house.balance(&b, &usd).unwrap().available, 100.into());
    }
}
