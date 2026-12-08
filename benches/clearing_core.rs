use std::hint::black_box;

use criterion::{BatchSize, Criterion, Throughput, criterion_group, criterion_main};
use rust_decimal::Decimal;
use switch_domain::{
    ClearingHouse, Currency, DnsBatch, EndToEndId, ParticipantBic, ParticipantId,
    PaymentInstruction, PaymentKey,
};

fn setup_house(debtor_available: Decimal) -> (ClearingHouse, PaymentInstruction) {
    let debtor = ParticipantId::new("BANKUS33").unwrap();
    let creditor = ParticipantId::new("BANKGB2L").unwrap();
    let currency = Currency("USD".into());

    let mut house = ClearingHouse::default();
    house
        .open_position(debtor.clone(), currency.clone(), debtor_available)
        .unwrap();
    house
        .open_position(creditor.clone(), currency.clone(), Decimal::ZERO)
        .unwrap();

    let instruction = PaymentInstruction {
        key: PaymentKey {
            debtor,
            end_to_end_id: EndToEndId("E2E-BENCH-001".into()),
        },
        creditor,
        currency,
        amount: Decimal::new(15000, 2),
    };

    (house, instruction)
}

fn bench_clearing_core(c: &mut Criterion) {
    let mut group = c.benchmark_group("clearing_core");
    group.throughput(Throughput::Elements(1));

    group.bench_function("submit_reserve", |b| {
        b.iter_batched(
            || setup_house(Decimal::new(100_000, 2)),
            |(mut house, instruction)| {
                house.submit(black_box(instruction)).unwrap();
                house
            },
            BatchSize::SmallInput,
        );
    });

    group.bench_function("submit_and_accept", |b| {
        b.iter_batched(
            || setup_house(Decimal::new(100_000, 2)),
            |(mut house, instruction)| {
                let key = instruction.key.clone();
                house.submit(black_box(instruction)).unwrap();
                house.accept(black_box(&key)).unwrap();
                house
            },
            BatchSize::SmallInput,
        );
    });

    group.bench_function("submit_insufficient_liquidity_am04", |b| {
        b.iter_batched(
            || setup_house(Decimal::new(1000, 2)),
            |(mut house, instruction)| {
                let _ = house.submit(black_box(instruction));
                house
            },
            BatchSize::SmallInput,
        );
    });

    group.bench_function("submit_accept_and_return", |b| {
        b.iter_batched(
            || setup_house(Decimal::new(100_000, 2)),
            |(mut house, instruction)| {
                let key = instruction.key.clone();
                let amount = instruction.amount;
                house.submit(black_box(instruction)).unwrap();
                house.accept(black_box(&key)).unwrap();
                house
                    .return_payment(black_box(&key), amount, Some("AC04".into()))
                    .unwrap();
                house
            },
            BatchSize::SmallInput,
        );
    });

    group.finish();
}

fn bench_participant_validation(c: &mut Criterion) {
    let mut group = c.benchmark_group("participant_validation");
    group.throughput(Throughput::Elements(1));

    group.bench_function("participant_bic_valid_8", |b| {
        b.iter(|| ParticipantBic::new(black_box("BANKUS33")).unwrap());
    });

    group.bench_function("participant_bic_invalid", |b| {
        b.iter(|| ParticipantBic::new(black_box("BAD")).is_err());
    });

    group.bench_function("participant_id_valid_bic", |b| {
        b.iter(|| ParticipantId::new(black_box("BANKGB2LXXX")).unwrap());
    });

    group.bench_function("participant_id_non_bank", |b| {
        b.iter(|| ParticipantId::new(black_box("FINTECH_ZA_01")).unwrap());
    });

    group.finish();
}

fn setup_dns_batch(count: usize) -> (ClearingHouse, DnsBatch) {
    let p1 = ParticipantId::new("BANKUS33").unwrap();
    let p2 = ParticipantId::new("BANKGB2L").unwrap();
    let currency = Currency("USD".into());

    let mut house = ClearingHouse::default();
    house
        .open_position(p1.clone(), currency.clone(), Decimal::new(1_000_000, 2))
        .unwrap();
    house
        .open_position(p2.clone(), currency.clone(), Decimal::new(1_000_000, 2))
        .unwrap();

    let mut batch = DnsBatch::default();
    for i in 0..count {
        let (debtor, creditor) = if i % 2 == 0 {
            (p1.clone(), p2.clone())
        } else {
            (p2.clone(), p1.clone())
        };
        batch
            .enqueue(PaymentInstruction {
                key: PaymentKey {
                    debtor,
                    end_to_end_id: EndToEndId(format!("E2E-DNS-{i:04}")),
                },
                creditor,
                currency: currency.clone(),
                amount: Decimal::new(10000 + (i as i64 * 100), 2),
            })
            .unwrap();
    }

    (house, batch)
}

fn bench_dns_netting(c: &mut Criterion) {
    let mut group = c.benchmark_group("dns_netting");
    group.throughput(Throughput::Elements(10));

    let (_, batch) = setup_dns_batch(10);
    group.bench_function("net_positions_10_transfers", |b| {
        b.iter(|| black_box(&batch).net_positions());
    });

    group.bench_function("settle_10_transfers", |b| {
        b.iter_batched(
            || setup_dns_batch(10),
            |(mut house, batch)| {
                let positions = batch.settle(black_box(&mut house)).unwrap();
                (house, positions)
            },
            BatchSize::SmallInput,
        );
    });

    group.finish();
}

criterion_group!(
    benches,
    bench_clearing_core,
    bench_participant_validation,
    bench_dns_netting
);
criterion_main!(benches);
