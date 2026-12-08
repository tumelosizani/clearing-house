use std::hint::black_box;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use iso20022_codec::{
    MessageFormat, Pacs002, TransactionStatus, decode_pacs008_any, encode_pacs002, encode_pacs008,
};

const SAMPLE_PACS008_XML: &str = r#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.008.001.14">
  <FIToFICstmrCdtTrf>
    <GrpHdr>
      <MsgId>MSG-20261127-001</MsgId>
      <CreDtTm>2026-11-27T17:00:00Z</CreDtTm>
      <NbOfTxs>1</NbOfTxs>
      <SttlmInf>
        <SttlmMtd>CLRG</SttlmMtd>
      </SttlmInf>
    </GrpHdr>
    <CdtTrfTxInf>
      <PmtId>
        <EndToEndId>E2E-20261127-001</EndToEndId>
      </PmtId>
      <IntrBkSttlmAmt Ccy="USD">150.00</IntrBkSttlmAmt>
      <ChrgBr>SLEV</ChrgBr>
      <Dbtr>
        <Nm>Alice</Nm>
      </Dbtr>
      <DbtrAgt>
        <FinInstnId>
          <BICFI>BANKUS33</BICFI>
        </FinInstnId>
      </DbtrAgt>
      <CdtrAgt>
        <FinInstnId>
          <BICFI>BANKGB2L</BICFI>
        </FinInstnId>
      </CdtrAgt>
      <Cdtr>
        <Nm>Bob</Nm>
      </Cdtr>
    </CdtTrfTxInf>
  </FIToFICstmrCdtTrf>
</Document>"#;

const SAMPLE_PACS008_JSON: &str = r#"{
  "groupHeader": {
    "messageIdentification": "MSG-20261127-002",
    "creationDateTime": "2026-11-27T17:01:00Z",
    "numberOfTransactions": "1",
    "settlementMethod": "CLRG"
  },
  "creditTransferTransaction": [
    {
      "paymentIdentification": {
        "endToEndIdentification": "E2E-20261127-002"
      },
      "settlementAmount": {
        "amount": "250.50",
        "currency": "USD"
      },
      "chargeBearer": "SLEV",
      "debtor": {
        "name": "Alice"
      },
      "debtorAgent": {
        "bicfi": "BANKUS33"
      },
      "creditorAgent": {
        "bicfi": "BANKGB2L"
      },
      "creditor": {
        "name": "Bob"
      }
    }
  ]
}"#;

fn bench_pacs008_codec(c: &mut Criterion) {
    let mut group = c.benchmark_group("pacs008_codec");
    group.throughput(Throughput::Elements(1));

    group.bench_function("decode_pacs008_v14_xml", |b| {
        b.iter(|| decode_pacs008_any(black_box(SAMPLE_PACS008_XML), MessageFormat::Xml).unwrap());
    });

    group.bench_function("decode_pacs008_v14_json", |b| {
        b.iter(|| decode_pacs008_any(black_box(SAMPLE_PACS008_JSON), MessageFormat::Json).unwrap());
    });

    let report = Pacs002 {
        msg_id: "STS-MSG-20261127-001".to_string(),
        original_end_to_end_id: "E2E-20261127-001".to_string(),
        status: TransactionStatus::AcceptedSettlementCompleted,
        reason_code: None,
    };

    group.bench_function("encode_pacs002_xml", |b| {
        b.iter(|| encode_pacs002(black_box(&report), MessageFormat::Xml).unwrap());
    });

    group.bench_function("encode_pacs002_json", |b| {
        b.iter(|| encode_pacs002(black_box(&report), MessageFormat::Json).unwrap());
    });

    let pacs008 = decode_pacs008_any(SAMPLE_PACS008_XML, MessageFormat::Xml).unwrap();

    group.bench_function("encode_pacs008_v14_xml", |b| {
        b.iter(|| encode_pacs008(black_box(&pacs008), MessageFormat::Xml).unwrap());
    });

    group.bench_function("encode_pacs008_v14_json", |b| {
        b.iter(|| encode_pacs008(black_box(&pacs008), MessageFormat::Json).unwrap());
    });

    group.bench_function("from_media_type_xml", |b| {
        b.iter(|| {
            MessageFormat::from_media_type(black_box("application/xml; charset=utf-8")).unwrap()
        });
    });

    group.finish();
}

criterion_group!(benches, bench_pacs008_codec);
criterion_main!(benches);
