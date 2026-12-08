use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use sqlx::{PgPool, postgres::PgPoolOptions};
use switch_app::{
    AliasService, DnsService, ParticipantService, PaymentService, RecallService, XmlDsigVerifier,
    sign_xml,
};
use switch_domain::{Currency, EndToEndId, ParticipantId, PaymentKey};
use switch_postgres::{AliasStore, ClearingStore, DnsStore, ParticipantStore, RecallStore};
use tower::ServiceExt;

use crate::{AppState, app, security};

fn test_app(pool: PgPool) -> Router {
    let clearing = ClearingStore::from_pool(pool.clone());
    let participants = ParticipantService {
        participants: ParticipantStore::from_pool(pool.clone()),
        clearing: clearing.clone(),
    };
    app(AppState {
        payments: PaymentService {
            clearing: clearing.clone(),
            participants: Some(participants.clone()),
            creditor: None,
            xmldsig: None,
            archiver: None,
        },
        recalls: RecallService {
            recalls: RecallStore::from_pool(pool.clone()),
            clearing,
            participants: Some(participants.clone()),
            xmldsig: None,
            archiver: None,
        },
        aliases: AliasService {
            aliases: AliasStore::from_pool(pool.clone()),
        },
        dns: DnsService {
            dns: DnsStore::from_pool(pool),
            participants: Some(participants.clone()),
        },
        participants,
        admin_api_key: None,
        settlement_authority_bic: None,
        max_body_bytes: crate::DEFAULT_MAX_BODY_BYTES,
        rate_limiter: None,
    })
}

fn validation_app() -> Router {
    let pool = PgPoolOptions::new()
        .connect_lazy("postgres://localhost/unused")
        .unwrap();
    test_app(pool)
}

async fn prefund(pool: PgPool) -> (PgPool, ClearingStore) {
    let clearing = ClearingStore::from_pool(pool.clone());
    let currency = Currency("USD".into());
    for (bic, amount) in [("BANKUS33", 400), ("BANKGB2L", 0)] {
        clearing
            .open_position(&ParticipantId::new(bic).unwrap(), &currency, amount.into())
            .await
            .unwrap();
    }
    (pool, clearing)
}

const SINGLE_XML: &str = r#"
    <Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.008.001.14">
      <FIToFICstmrCdtTrf>
        <GrpHdr>
          <MsgId>MSG-1</MsgId>
          <CreDtTm>2026-11-27T17:00:00Z</CreDtTm>
          <NbOfTxs>1</NbOfTxs>
          <SttlmInf><SttlmMtd>CLRG</SttlmMtd></SttlmInf>
        </GrpHdr>
        <CdtTrfTxInf>
          <PmtId><EndToEndId>E2E-1</EndToEndId></PmtId>
          <IntrBkSttlmAmt Ccy="USD">150.00</IntrBkSttlmAmt>
          <ChrgBr>SLEV</ChrgBr>
          <Dbtr><Nm>Alice</Nm></Dbtr>
          <DbtrAgt><FinInstnId><BICFI>BANKUS33</BICFI></FinInstnId></DbtrAgt>
          <CdtrAgt><FinInstnId><BICFI>BANKGB2L</BICFI></FinInstnId></CdtrAgt>
          <Cdtr><Nm>Bob</Nm></Cdtr>
        </CdtTrfTxInf>
      </FIToFICstmrCdtTrf>
    </Document>"#;

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires a PostgreSQL DATABASE_URL with permission to create test databases"]
async fn pacs008_accepts_xml_and_returns_xml(pool: PgPool) {
    let req = Request::builder()
        .method("POST")
        .uri("/v1/pacs008")
        .header(header::CONTENT_TYPE, "application/xml")
        .body(Body::from(SINGLE_XML))
        .unwrap();

    let (pool, _) = prefund(pool).await;
    let resp = test_app(pool).oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/xml"
    );
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let body = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(body.contains("<status>ACCP</status>"));
}

const SINGLE_JSON: &str = r#"{
      "groupHeader": {
        "messageIdentification": "MSG-2",
        "creationDateTime": "2026-11-27T17:00:00Z",
        "numberOfTransactions": "1",
        "settlementMethod": "CLRG"
      },
      "creditTransferTransaction": [{
        "paymentIdentification": { "endToEndIdentification": "E2E-2" },
        "settlementAmount": { "amount": "250.50", "currency": "USD" },
        "chargeBearer": "SLEV",
        "debtor": { "name": "Alice" },
        "debtorAgent": { "bicfi": "BANKUS33" },
        "creditorAgent": { "bicfi": "BANKGB2L" },
        "creditor": { "name": "Bob" }
      }]
    }"#;

async fn submit_json(pool: &PgPool, payload: String) -> String {
    let req = Request::builder()
        .method("POST")
        .uri("/v1/pacs008")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json")
        .body(Body::from(payload))
        .unwrap();

    let resp = test_app(pool.clone()).oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/json"
    );
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires a PostgreSQL DATABASE_URL with permission to create test databases"]
async fn pacs008_reports_durable_outcomes_and_does_not_repost_on_retry(pool: PgPool) {
    let (pool, clearing) = prefund(pool).await;
    let submitted = submit_json(&pool, SINGLE_JSON.into()).await;
    assert!(submitted.contains("\"transactionStatus\":\"ACCP\""));
    assert_eq!(submit_json(&pool, SINGLE_JSON.into()).await, submitted);

    let changed = SINGLE_JSON.replace("250.50", "250.51");
    assert!(
        submit_json(&pool, changed)
            .await
            .contains("\"statusReasonCode\":\"DU03\"")
    );
    let insufficient = SINGLE_JSON
        .replace("E2E-2", "E2E-3")
        .replace("MSG-2", "MSG-3");
    let rejected = submit_json(&pool, insufficient).await;
    assert!(rejected.contains("\"transactionStatus\":\"RJCT\""));
    assert!(rejected.contains("\"statusReasonCode\":\"AM04\""));

    let postings: i64 = sqlx::query_scalar("SELECT count(*) FROM clearing_postings")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(postings, 2);

    clearing
        .accept(&PaymentKey {
            debtor: ParticipantId::new("BANKUS33").unwrap(),
            end_to_end_id: EndToEndId("E2E-2".into()),
        })
        .await
        .unwrap();
    let settled = submit_json(&pool, SINGLE_JSON.into()).await;
    assert!(settled.contains("\"transactionStatus\":\"ACSC\""));
    let postings: i64 = sqlx::query_scalar("SELECT count(*) FROM clearing_postings")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(postings, 4);
}

async fn assert_multi_transfer_rejected(content_type: &str, payload: String) {
    let req = Request::post("/v1/pacs008")
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(payload))
        .unwrap();
    let response = validation_app().oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/problem+json"
    );
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["status"], 400);
    assert_eq!(json["code"], "bad_request");
    assert_eq!(json["detail"], "pacs.008 supports exactly one CdtTrfTxInf");
}

#[tokio::test]
async fn pacs008_rejects_multiple_xml_transfers() {
    let start = SINGLE_XML.find("<CdtTrfTxInf>").unwrap();
    let end = SINGLE_XML.find("</CdtTrfTxInf>").unwrap() + "</CdtTrfTxInf>".len();
    let transaction = &SINGLE_XML[start..end];
    let payload = SINGLE_XML
        .replace("<NbOfTxs>1</NbOfTxs>", "<NbOfTxs>2</NbOfTxs>")
        .replace(transaction, &transaction.repeat(2));
    assert_multi_transfer_rejected("application/xml", payload).await;
}

#[tokio::test]
async fn pacs008_rejects_multiple_json_transfers() {
    let start = SINGLE_JSON.find("[{").unwrap() + 1;
    let end = SINGLE_JSON.find("}]").unwrap() + 1;
    let transaction = &SINGLE_JSON[start..end];
    let payload = SINGLE_JSON
        .replace(
            r#""numberOfTransactions": "1""#,
            r#""numberOfTransactions": "2""#,
        )
        .replace(transaction, &format!("{transaction},{transaction}"));
    assert_multi_transfer_rejected("application/json", payload).await;
}

#[tokio::test]
async fn pacs008_rejects_invalid_bic_with_ac01() {
    let json = r#"{
      "groupHeader": {
        "messageIdentification": "MSG-3",
        "creationDateTime": "2026-11-27T17:00:00Z",
        "numberOfTransactions": "1",
        "settlementMethod": "CLRG"
      },
      "creditTransferTransaction": [{
        "paymentIdentification": { "endToEndIdentification": "E2E-3" },
        "settlementAmount": { "amount": "100.00", "currency": "USD" },
        "chargeBearer": "SLEV",
        "debtor": { "name": "Alice" },
        "debtorAgent": { "bicfi": "BAD" },
        "creditorAgent": { "bicfi": "BANKGB2L" },
        "creditor": { "name": "Bob" }
      }]
    }"#;

    let req = Request::builder()
        .method("POST")
        .uri("/v1/pacs008")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json))
        .unwrap();

    let resp = validation_app().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let body = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(body.contains("\"transactionStatus\":\"RJCT\""));
    assert!(body.contains("\"statusReasonCode\":\"AC01\""));
}

#[tokio::test]
async fn pacs008_all_supported_versions_decode_and_validate() {
    for &(_, _, namespace) in iso20022_codec::Pacs008Version::ALL {
        let xml = SINGLE_XML
            .replace("urn:iso:std:iso:20022:tech:xsd:pacs.008.001.14", namespace)
            .replace("<BICFI>BANKUS33</BICFI>", "<BICFI>BAD</BICFI>");
        let req = Request::builder()
            .method("POST")
            .uri("/v1/pacs008")
            .header(header::CONTENT_TYPE, "application/xml")
            .header(header::ACCEPT, "application/json")
            .body(Body::from(xml))
            .unwrap();

        let resp = validation_app().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "namespace {namespace}");
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let body = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(body.contains("\"transactionStatus\":\"RJCT\""));
        assert!(body.contains("\"statusReasonCode\":\"AC01\""));
        assert!(body.contains("\"originalEndToEndIdentification\":\"E2E-1\""));
    }
}

#[tokio::test]
async fn pacs008_rejects_unsupported_version_with_400() {
    let xml = SINGLE_XML.replace(
        "urn:iso:std:iso:20022:tech:xsd:pacs.008.001.14",
        "urn:iso:std:iso:20022:tech:xsd:pacs.008.001.08",
    );
    let req = Request::builder()
        .method("POST")
        .uri("/v1/pacs008")
        .header(header::CONTENT_TYPE, "application/xml")
        .body(Body::from(xml))
        .unwrap();

    let resp = validation_app().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn pacs004_rejects_invalid_bic_with_ac01() {
    let json = r#"{
        "groupHeader": {
            "messageIdentification": "RTR-1",
            "creationDateTime": "2026-11-28T19:00:00Z",
            "numberOfTransactions": "1",
            "settlementMethod": "CLRG"
        },
        "transactionInformation": [
            {
                "returnIdentification": "RTR-TX-1",
                "originalEndToEndIdentification": "E2E-1",
                "returnedInterbankSettlementAmount": { "amount": "150.00", "currency": "USD" },
                "returnReasonInformation": [{ "code": "AC04" }],
                "debtorAgent": { "bicfi": "BAD" }
            }
        ]
    }"#;

    let req = Request::builder()
        .method("POST")
        .uri("/v1/pacs004")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json")
        .body(Body::from(json))
        .unwrap();

    let resp = validation_app().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let body = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(body.contains("\"transactionStatus\":\"RJCT\""));
    assert!(body.contains("\"statusReasonCode\":\"AC01\""));
    assert!(body.contains("\"originalEndToEndIdentification\":\"E2E-1\""));
}

#[tokio::test]
async fn pacs004_rejects_unsupported_namespace_with_400() {
    let xml = r#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.004.001.09"></Document>"#;
    let req = Request::builder()
        .method("POST")
        .uri("/v1/pacs004")
        .header(header::CONTENT_TYPE, "application/xml")
        .body(Body::from(xml))
        .unwrap();

    let resp = validation_app().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn pacs008_enforces_xmldsig_when_configured() {
    let signing_key = ed25519_dalek::SigningKey::from_bytes(&[9u8; 32]);
    let mut keys = std::collections::HashMap::new();
    keys.insert("BANKUS33".to_string(), signing_key.verifying_key());

    let pool = PgPoolOptions::new()
        .connect_lazy("postgres://localhost/unused")
        .unwrap();
    let clearing = ClearingStore::from_pool(pool.clone());
    let participants = ParticipantService {
        participants: ParticipantStore::from_pool(pool.clone()),
        clearing: clearing.clone(),
    };
    let router = app(AppState {
        payments: PaymentService {
            clearing: clearing.clone(),
            participants: Some(participants.clone()),
            creditor: None,
            xmldsig: Some(XmlDsigVerifier::new(keys)),
            archiver: None,
        },
        recalls: RecallService {
            recalls: RecallStore::from_pool(pool.clone()),
            clearing,
            participants: Some(participants.clone()),
            xmldsig: None,
            archiver: None,
        },
        aliases: AliasService {
            aliases: AliasStore::from_pool(pool.clone()),
        },
        dns: DnsService {
            dns: DnsStore::from_pool(pool),
            participants: Some(participants.clone()),
        },
        participants,
        admin_api_key: None,
        settlement_authority_bic: None,
        max_body_bytes: crate::DEFAULT_MAX_BODY_BYTES,
        rate_limiter: None,
    });

    let xml = SINGLE_XML.replace("<BICFI>BANKUS33</BICFI>", "<BICFI>BAD</BICFI>");
    let unsigned_req = Request::builder()
        .method("POST")
        .uri("/v1/pacs008")
        .header(header::CONTENT_TYPE, "application/xml")
        .body(Body::from(xml.clone()))
        .unwrap();
    let resp = router.clone().oneshot(unsigned_req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    let signed_xml = sign_xml(&xml, &signing_key, "BANKUS33").unwrap();
    let signed_req = Request::builder()
        .method("POST")
        .uri("/v1/pacs008")
        .header(header::CONTENT_TYPE, "application/xml")
        .body(Body::from(signed_xml))
        .unwrap();
    let resp = router.oneshot(signed_req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn pacs008_rejects_mtls_participant_mismatch_with_403() {
    let mut req = Request::builder()
        .method("POST")
        .uri("/v1/pacs008")
        .header(header::CONTENT_TYPE, "application/xml")
        .body(Body::from(SINGLE_XML))
        .unwrap();
    req.extensions_mut()
        .insert(security::AuthenticatedParticipant(Some(
            "OTHERBIC".to_string(),
        )));
    let resp = validation_app().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn api_error_maps_domain_errors_and_hides_internal_details() {
    use axum::response::IntoResponse;
    use switch_app::AppError;
    use switch_domain::{ClearingError, SettlementState, SwitchError};
    use switch_postgres::StorageError;

    let cases = vec![
        (
            crate::error::ApiError::from(AppError::from(StorageError::Clearing(
                ClearingError::UnknownPayment,
            ))),
            StatusCode::NOT_FOUND,
            "not_found",
            None,
        ),
        (
            crate::error::ApiError::from(AppError::from(StorageError::Clearing(
                ClearingError::InvalidState(SettlementState::Settled),
            ))),
            StatusCode::CONFLICT,
            "conflict",
            None,
        ),
        (
            crate::error::ApiError::from(AppError::from(StorageError::Clearing(
                ClearingError::Scheme(SwitchError::InsufficientLiquidity),
            ))),
            StatusCode::UNPROCESSABLE_ENTITY,
            "unprocessable_entity",
            None,
        ),
        (
            crate::error::ApiError::from(AppError::Internal("secret db connection string".into())),
            StatusCode::INTERNAL_SERVER_ERROR,
            "clearing_unavailable",
            Some("Clearing unavailable"),
        ),
    ];

    for (err, expected_status, expected_code, expected_detail) in cases {
        let resp = err.into_response();
        assert_eq!(resp.status(), expected_status);
        assert_eq!(
            resp.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/problem+json"
        );
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["status"], expected_status.as_u16());
        assert_eq!(json["code"], expected_code);
        if let Some(detail) = expected_detail {
            assert_eq!(json["detail"], detail);
            assert!(!String::from_utf8_lossy(&bytes).contains("secret db"));
        }
    }
}

#[tokio::test]
async fn get_payment_rejects_invalid_bic_with_bad_request() {
    let req = Request::builder()
        .method("GET")
        .uri("/v1/payments/BAD%20ID/E2E-1")
        .body(Body::empty())
        .unwrap();

    let resp = validation_app().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires a PostgreSQL DATABASE_URL with permission to create test databases"]
async fn get_payment_returns_not_found_for_unknown_payment(pool: PgPool) {
    let req = Request::builder()
        .method("GET")
        .uri("/v1/payments/BANKUS33/E2E-MISSING")
        .body(Body::empty())
        .unwrap();

    let resp = test_app(pool).oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires a PostgreSQL DATABASE_URL with permission to create test databases"]
async fn get_payment_returns_json_and_xml_and_enforces_mtls_party(pool: PgPool) {
    let (pool, _) = prefund(pool).await;
    let app = test_app(pool);

    let submit = Request::builder()
        .method("POST")
        .uri("/v1/pacs008")
        .header(header::CONTENT_TYPE, "application/xml")
        .body(Body::from(SINGLE_XML))
        .unwrap();
    let submit_resp = app.clone().oneshot(submit).await.unwrap();
    assert_eq!(submit_resp.status(), StatusCode::OK);

    // Default JSON response
    let get_json = Request::builder()
        .method("GET")
        .uri("/v1/payments/BANKUS33/E2E-1")
        .body(Body::empty())
        .unwrap();
    let json_resp = app.clone().oneshot(get_json).await.unwrap();
    assert_eq!(json_resp.status(), StatusCode::OK);
    assert_eq!(
        json_resp.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/json"
    );
    let bytes = axum::body::to_bytes(json_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["debtor"], "BANKUS33");
    assert_eq!(body["creditor"], "BANKGB2L");
    assert_eq!(body["endToEndId"], "E2E-1");
    assert_eq!(body["currency"], "USD");
    assert_eq!(body["amount"], "150.00");
    assert_eq!(body["state"], "Reserved");

    // XML pacs.002 response when requested via Accept
    let get_xml = Request::builder()
        .method("GET")
        .uri("/v1/payments/BANKUS33/E2E-1")
        .header(header::ACCEPT, "application/xml")
        .body(Body::empty())
        .unwrap();
    let xml_resp = app.clone().oneshot(get_xml).await.unwrap();
    assert_eq!(xml_resp.status(), StatusCode::OK);
    assert_eq!(
        xml_resp.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/xml"
    );
    let xml_bytes = axum::body::to_bytes(xml_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let xml_body = String::from_utf8(xml_bytes.to_vec()).unwrap();
    assert!(xml_body.contains("<status>ACCP</status>"));

    // Creditor party is authorized via mTLS
    let mut creditor_req = Request::builder()
        .method("GET")
        .uri("/v1/payments/BANKUS33/E2E-1")
        .body(Body::empty())
        .unwrap();
    creditor_req
        .extensions_mut()
        .insert(security::AuthenticatedParticipant(Some(
            "BANKGB2L".to_owned(),
        )));
    let creditor_resp = app.clone().oneshot(creditor_req).await.unwrap();
    assert_eq!(creditor_resp.status(), StatusCode::OK);

    // Unrelated third-party BIC is forbidden
    let mut third_party_req = Request::builder()
        .method("GET")
        .uri("/v1/payments/BANKUS33/E2E-1")
        .body(Body::empty())
        .unwrap();
    third_party_req
        .extensions_mut()
        .insert(security::AuthenticatedParticipant(Some(
            "BANKDEFF".to_owned(),
        )));
    let third_party_resp = app.oneshot(third_party_req).await.unwrap();
    assert_eq!(third_party_resp.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn admin_routes_enforce_bearer_or_header_key_when_configured() {
    let pool = PgPoolOptions::new()
        .connect_lazy("postgres://localhost/unused")
        .unwrap();
    let clearing = ClearingStore::from_pool(pool.clone());
    let participants = ParticipantService {
        participants: ParticipantStore::from_pool(pool.clone()),
        clearing: clearing.clone(),
    };
    let router = app(AppState {
        payments: PaymentService {
            clearing: clearing.clone(),
            participants: Some(participants.clone()),
            creditor: None,
            xmldsig: None,
            archiver: None,
        },
        recalls: RecallService {
            recalls: RecallStore::from_pool(pool.clone()),
            clearing,
            participants: Some(participants.clone()),
            xmldsig: None,
            archiver: None,
        },
        aliases: AliasService {
            aliases: AliasStore::from_pool(pool.clone()),
        },
        dns: DnsService {
            dns: DnsStore::from_pool(pool),
            participants: Some(participants.clone()),
        },
        participants,
        admin_api_key: Some("super-secret-admin-key".to_owned()),
        settlement_authority_bic: None,
        max_body_bytes: crate::DEFAULT_MAX_BODY_BYTES,
        rate_limiter: None,
    });

    // Missing credentials -> 401
    let unauth_req = Request::builder()
        .method("GET")
        .uri("/v1/participants")
        .body(Body::empty())
        .unwrap();
    let unauth_resp = router.clone().oneshot(unauth_req).await.unwrap();
    assert_eq!(unauth_resp.status(), StatusCode::UNAUTHORIZED);

    // Wrong credentials -> 401
    let bad_req = Request::builder()
        .method("GET")
        .uri("/v1/participants")
        .header(header::AUTHORIZATION, "Bearer wrong-key")
        .body(Body::empty())
        .unwrap();
    let bad_resp = router.clone().oneshot(bad_req).await.unwrap();
    assert_eq!(bad_resp.status(), StatusCode::UNAUTHORIZED);

    // Public /health remains accessible without admin key -> 200
    let health_req = Request::builder()
        .method("GET")
        .uri("/health")
        .body(Body::empty())
        .unwrap();
    let health_resp = router.oneshot(health_req).await.unwrap();
    assert_eq!(health_resp.status(), StatusCode::OK);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires a PostgreSQL DATABASE_URL with permission to create test databases"]
async fn participants_config_supports_direct_non_bank_sponsored_settlement_and_dns(pool: PgPool) {
    let cfg = switch_app::ParticipantsFileConfig::from_toml_str(
        r#"
[[participants]]
id = "BANKGB2L"
name = "UK Sponsor Bank"
kind = "bank"
settlement = { mode = "direct" }
supportedCurrencies = ["ZAR"]
maxTxAmount = "100000.00"

[[participants]]
id = "FINTECH01"
name = "Direct Fintech"
kind = "non_bank"
settlement = { mode = "direct" }
endpointUrl = "http://127.0.0.1:8083/v1/pacs008"
supportedCurrencies = ["ZAR"]
maxTxAmount = "5000.00"

[[participants]]
id = "WALLETZA1"
name = "Sponsored Wallet"
kind = "non_bank"
settlement = { mode = "sponsored", sponsor = "BANKGB2L" }
endpointUrl = "http://127.0.0.1:8084/v1/pacs008"
supportedCurrencies = ["ZAR"]
maxTxAmount = "1000.00"

[[openingBalances]]
participant = "BANKGB2L"
currency = "ZAR"
available = "5000.00"

[[openingBalances]]
participant = "FINTECH01"
currency = "ZAR"
available = "2000.00"
"#,
    )
    .unwrap();

    let clearing = ClearingStore::from_pool(pool.clone());
    let participants = ParticipantService {
        participants: ParticipantStore::from_pool(pool.clone()),
        clearing: clearing.clone(),
    };
    participants.seed_config(&cfg).await.unwrap();
    let router = test_app(pool);

    // 1. Exceeding WALLETZA1 maxTxAmount (1000.00) -> RJCT AM02
    let over_limit_xml = r#"
    <Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.008.001.14">
      <FIToFICstmrCdtTrf>
        <GrpHdr>
          <MsgId>MSG-NB-LIMIT</MsgId>
          <CreDtTm>2026-11-29T12:00:00Z</CreDtTm>
          <NbOfTxs>1</NbOfTxs>
          <SttlmInf><SttlmMtd>CLRG</SttlmMtd></SttlmInf>
        </GrpHdr>
        <CdtTrfTxInf>
          <PmtId><EndToEndId>E2E-NB-LIMIT</EndToEndId></PmtId>
          <IntrBkSttlmAmt Ccy="ZAR">1500.00</IntrBkSttlmAmt>
          <ChrgBr>SLEV</ChrgBr>
          <Dbtr><Nm>Alice</Nm></Dbtr>
          <DbtrAgt><FinInstnId><ClrSysMmbId><MmbId>FINTECH01</MmbId></ClrSysMmbId></FinInstnId></DbtrAgt>
          <CdtrAgt><FinInstnId><Othr><Id>WALLETZA1</Id></Othr></FinInstnId></CdtrAgt>
          <Cdtr><Nm>Bob</Nm></Cdtr>
        </CdtTrfTxInf>
      </FIToFICstmrCdtTrf>
    </Document>"#;
    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/pacs008")
                .header(header::CONTENT_TYPE, "application/xml")
                .body(Body::from(over_limit_xml))
                .unwrap(),
        )
        .await
        .unwrap();
    let body = String::from_utf8(
        axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(body.contains("<status>RJCT</status>"));
    assert!(body.contains("<reason_code>AM02</reason_code>"));

    // 2. Valid DNS transfer from FINTECH01 -> WALLETZA1 settles onto BANKGB2L's position
    let dns_xml = over_limit_xml
        .replace("E2E-NB-LIMIT", "E2E-NB-DNS-1")
        .replace("1500.00", "250.00");
    let dns_resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/dns/pacs008?batch=BATCH-NB-1")
                .header(header::CONTENT_TYPE, "application/xml")
                .body(Body::from(dns_xml))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dns_resp.status(), StatusCode::OK);

    let close_resp = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/dns/batches/close?batch=BATCH-NB-1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(close_resp.status(), StatusCode::OK);

    let zar = Currency("ZAR".into());
    assert_eq!(
        clearing
            .balance(&ParticipantId::new("FINTECH01").unwrap(), &zar)
            .await
            .unwrap()
            .unwrap()
            .available,
        rust_decimal::Decimal::new(175000, 2)
    );
    assert_eq!(
        clearing
            .balance(&ParticipantId::new("BANKGB2L").unwrap(), &zar)
            .await
            .unwrap()
            .unwrap()
            .available,
        rust_decimal::Decimal::new(525000, 2)
    );
}

#[tokio::test]
async fn gateway_enforces_max_body_limit_and_rate_limit() {
    let pool = PgPoolOptions::new()
        .connect_lazy("postgres://localhost/unused")
        .unwrap();
    let clearing = ClearingStore::from_pool(pool.clone());
    let participants = ParticipantService {
        participants: ParticipantStore::from_pool(pool.clone()),
        clearing: clearing.clone(),
    };
    let router = app(AppState {
        payments: PaymentService {
            clearing: clearing.clone(),
            participants: Some(participants.clone()),
            creditor: None,
            xmldsig: None,
            archiver: None,
        },
        recalls: RecallService {
            recalls: RecallStore::from_pool(pool.clone()),
            clearing,
            participants: Some(participants.clone()),
            xmldsig: None,
            archiver: None,
        },
        aliases: AliasService {
            aliases: AliasStore::from_pool(pool.clone()),
        },
        dns: DnsService {
            dns: DnsStore::from_pool(pool),
            participants: Some(participants.clone()),
        },
        participants,
        admin_api_key: None,
        settlement_authority_bic: None,
        max_body_bytes: 64,
        rate_limiter: Some(security::RateLimiter::new(1)),
    });

    // 1. Oversized body (> 64 bytes) -> 413 Payload Too Large
    let oversized_req = Request::builder()
        .method("POST")
        .uri("/v1/pacs008")
        .header(header::CONTENT_TYPE, "application/xml")
        .body(Body::from(SINGLE_XML))
        .unwrap();
    let resp1 = router.clone().oneshot(oversized_req).await.unwrap();
    assert_eq!(resp1.status(), StatusCode::PAYLOAD_TOO_LARGE);

    // 2. Second non-health request in the same second -> 429 Too Many Requests
    let throttled_req = Request::builder()
        .method("POST")
        .uri("/v1/pacs008")
        .header(header::CONTENT_TYPE, "application/xml")
        .body(Body::from("<bad/>"))
        .unwrap();
    let resp2 = router.clone().oneshot(throttled_req).await.unwrap();
    assert_eq!(resp2.status(), StatusCode::TOO_MANY_REQUESTS);

    // 3. /health bypasses rate limiting -> 200 OK
    let health_req = Request::builder()
        .method("GET")
        .uri("/health")
        .body(Body::empty())
        .unwrap();
    let resp3 = router.oneshot(health_req).await.unwrap();
    assert_eq!(resp3.status(), StatusCode::OK);
}

#[test]
fn creditor_dispatcher_builds_https_capable_client() {
    let _client = crate::creditor::build_http_client();
}

#[tokio::test]
async fn pacs028_rejects_invalid_cardinality_and_missing_fields() {
    let router = validation_app();

    // 1. Missing TxInf -> 400 Bad Request
    let empty_tx_xml = r#"
    <Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.028.001.07">
      <FIToFIPmtStsReq>
        <GrpHdr>
          <MsgId>STSREQ-EMPTY</MsgId>
          <CreDtTm>2026-11-29T18:00:00Z</CreDtTm>
        </GrpHdr>
      </FIToFIPmtStsReq>
    </Document>"#;
    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/pacs028")
                .header(header::CONTENT_TYPE, "application/xml")
                .body(Body::from(empty_tx_xml))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // 2. Missing OrgnlEndToEndId -> 400 Bad Request
    let missing_e2e_xml = r#"
    <Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.028.001.07">
      <FIToFIPmtStsReq>
        <GrpHdr>
          <MsgId>STSREQ-NO-E2E</MsgId>
          <CreDtTm>2026-11-29T18:00:00Z</CreDtTm>
          <InstgAgt><FinInstnId><BICFI>BANKUS33</BICFI></FinInstnId></InstgAgt>
        </GrpHdr>
        <TxInf>
          <StsReqId>REQ-1</StsReqId>
        </TxInf>
      </FIToFIPmtStsReq>
    </Document>"#;
    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/pacs028")
                .header(header::CONTENT_TYPE, "application/xml")
                .body(Body::from(missing_e2e_xml))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // 3. Missing debtor agent -> 400 Bad Request
    let missing_agent_json = r#"{
      "groupHeader": {
        "messageIdentification": "STSREQ-NO-AGT",
        "creationDateTime": "2026-11-29T18:00:00Z"
      },
      "transactionInformation": [
        { "originalEndToEndIdentification": "E2E-1" }
      ]
    }"#;
    let resp = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/pacs028")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(missing_agent_json))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires a PostgreSQL DATABASE_URL with permission to create test databases"]
async fn pacs028_returns_pacs002_status_and_enforces_mtls_party(pool: PgPool) {
    let (pool, clearing) = prefund(pool).await;
    let router = test_app(pool);

    // 1. Unknown payment -> 404 Not Found
    let query_unknown_xml = r#"
    <Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.028.001.07">
      <FIToFIPmtStsReq>
        <GrpHdr>
          <MsgId>STSREQ-404</MsgId>
          <CreDtTm>2026-11-29T18:00:00Z</CreDtTm>
          <InstgAgt><FinInstnId><BICFI>BANKUS33</BICFI></FinInstnId></InstgAgt>
        </GrpHdr>
        <TxInf>
          <OrgnlEndToEndId>E2E-DOES-NOT-EXIST</OrgnlEndToEndId>
        </TxInf>
      </FIToFIPmtStsReq>
    </Document>"#;
    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/pacs028")
                .header(header::CONTENT_TYPE, "application/xml")
                .body(Body::from(query_unknown_xml))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);

    // 2. Submit a pacs.008 payment (Reserved)
    let submit_resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/pacs008")
                .header(header::CONTENT_TYPE, "application/xml")
                .body(Body::from(SINGLE_XML))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(submit_resp.status(), StatusCode::OK);

    // 3. Query Reserved payment via pacs.028 XML -> pacs.002 ACCP
    let query_xml = r#"
    <Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.028.001.07">
      <FIToFIPmtStsReq>
        <GrpHdr>
          <MsgId>STSREQ-1</MsgId>
          <CreDtTm>2026-11-29T18:00:00Z</CreDtTm>
        </GrpHdr>
        <TxInf>
          <OrgnlEndToEndId>E2E-1</OrgnlEndToEndId>
          <OrgnlTxRef>
            <DbtrAgt><FinInstnId><BICFI>BANKUS33</BICFI></FinInstnId></DbtrAgt>
          </OrgnlTxRef>
        </TxInf>
      </FIToFIPmtStsReq>
    </Document>"#;
    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/pacs028")
                .header(header::CONTENT_TYPE, "application/xml")
                .header(header::ACCEPT, "application/xml")
                .body(Body::from(query_xml))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let body_str = std::str::from_utf8(&body).unwrap();
    assert!(body_str.contains("ACCP"));
    assert!(body_str.contains("E2E-1"));

    // 4. Settle the payment and query via pacs.028 JSON -> pacs.002 ACSC
    clearing
        .accept(&PaymentKey {
            debtor: ParticipantId::new("BANKUS33").unwrap(),
            end_to_end_id: EndToEndId("E2E-1".into()),
        })
        .await
        .unwrap();

    let query_json = r#"{
      "groupHeader": {
        "messageIdentification": "STSREQ-2",
        "creationDateTime": "2026-11-29T18:01:00Z",
        "instructingAgent": { "bicfi": "BANKUS33" }
      },
      "transactionInformation": [
        { "originalEndToEndIdentification": "E2E-1" }
      ]
    }"#;
    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/pacs028")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ACCEPT, "application/json")
                .body(Body::from(query_json))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let body_str = std::str::from_utf8(&body).unwrap();
    assert!(body_str.contains("ACSC"));

    // 5. Third-party mTLS BIC -> 403 Forbidden
    let mut forbidden_req = Request::builder()
        .method("POST")
        .uri("/v1/pacs028")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(query_json))
        .unwrap();
    forbidden_req
        .extensions_mut()
        .insert(security::AuthenticatedParticipant(Some(
            "OTHERBIC".to_string(),
        )));
    let resp = router.oneshot(forbidden_req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn pacs004_v15_decodes_and_validates_invalid_bic_with_ac01() {
    let router = validation_app();
    let xml_v15 = r#"
    <Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.004.001.15">
      <PmtRtr>
        <GrpHdr>
          <MsgId>RTR-V15-1</MsgId>
          <CreDtTm>2026-11-29T18:10:00Z</CreDtTm>
          <NbOfTxs>1</NbOfTxs>
          <SttlmInf><SttlmMtd>CLRG</SttlmMtd></SttlmInf>
        </GrpHdr>
        <TxInf>
          <OrgnlEndToEndId>E2E-1</OrgnlEndToEndId>
          <RtrdIntrBkSttlmAmt Ccy="ZAR">100.00</RtrdIntrBkSttlmAmt>
          <DbtrAgt><FinInstnId><BICFI>BAD</BICFI></FinInstnId></DbtrAgt>
        </TxInf>
      </PmtRtr>
    </Document>"#;

    let resp = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/pacs004")
                .header(header::CONTENT_TYPE, "application/xml")
                .header(header::ACCEPT, "application/xml")
                .body(Body::from(xml_v15))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let body_str = std::str::from_utf8(&body).unwrap();
    assert!(body_str.contains("RJCT"));
    assert!(body_str.contains("AC01"));
}

#[tokio::test]
async fn camt056_camt029_and_pacs009_validation_checks() {
    let router = validation_app();

    // 1. camt.056 with no TxInf -> 400
    let empty_camt056 = r#"
    <Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.056.001.12">
      <FIToFIPmtCxlReq>
        <Assgnmt>
          <Id>ASSGN-1</Id>
          <Assgnr><Agt><FinInstnId><BICFI>BANKUS33</BICFI></FinInstnId></Agt></Assgnr>
          <Assgne><Agt><FinInstnId><BICFI>BANKGB2L</BICFI></FinInstnId></Agt></Assgne>
          <CreDtTm>2026-11-29T18:15:00Z</CreDtTm>
        </Assgnmt>
        <Undrlyg />
      </FIToFIPmtCxlReq>
    </Document>"#;
    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/camt056")
                .header(header::CONTENT_TYPE, "application/xml")
                .body(Body::from(empty_camt056))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // 2. camt.029 with unsupported Sts.Conf -> 400
    let bad_camt029 = r#"
    <Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.029.001.14">
      <RsltnOfInvstgtn>
        <Assgnmt>
          <Id>RES-1</Id>
          <Assgnr><Agt><FinInstnId><BICFI>BANKGB2L</BICFI></FinInstnId></Agt></Assgnr>
          <Assgne><Agt><FinInstnId><BICFI>BANKUS33</BICFI></FinInstnId></Agt></Assgne>
          <CreDtTm>2026-11-29T18:16:00Z</CreDtTm>
        </Assgnmt>
        <RslvdCase>
          <Id>CASE-1</Id>
          <Cretr><Agt><FinInstnId><BICFI>BANKUS33</BICFI></FinInstnId></Agt></Cretr>
        </RslvdCase>
        <Sts><Conf>UNKNOWN</Conf></Sts>
      </RsltnOfInvstgtn>
    </Document>"#;
    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/camt029")
                .header(header::CONTENT_TYPE, "application/xml")
                .body(Body::from(bad_camt029))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // 3. pacs.009 with invalid BIC -> 200 OK pacs.002 RJCT/AC01
    let bad_pacs009 = r#"
    <Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.009.001.13">
      <FICdtTrf>
        <GrpHdr>
          <MsgId>FI-BAD-1</MsgId>
          <CreDtTm>2026-11-29T18:20:00Z</CreDtTm>
          <NbOfTxs>1</NbOfTxs>
          <SttlmInf><SttlmMtd>CLRG</SttlmMtd></SttlmInf>
        </GrpHdr>
        <CdtTrfTxInf>
          <PmtId><EndToEndId>E2E-FI-BAD</EndToEndId></PmtId>
          <IntrBkSttlmAmt Ccy="USD">500.00</IntrBkSttlmAmt>
          <Dbtr><FinInstnId><BICFI>BAD</BICFI></FinInstnId></Dbtr>
          <Cdtr><FinInstnId><BICFI>BANKGB2L</BICFI></FinInstnId></Cdtr>
        </CdtTrfTxInf>
      </FICdtTrf>
    </Document>"#;
    let resp = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/pacs009")
                .header(header::CONTENT_TYPE, "application/xml")
                .header(header::ACCEPT, "application/xml")
                .body(Body::from(bad_pacs009))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let body_str = std::str::from_utf8(&body).unwrap();
    assert!(body_str.contains("RJCT"));
    assert!(body_str.contains("AC01"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires a PostgreSQL DATABASE_URL with permission to create test databases"]
async fn camt056_and_camt029_recall_reverses_settled_payment(pool: PgPool) {
    let (pool, clearing) = prefund(pool).await;
    let router = test_app(pool);

    // 1. Submit & settle pacs.008
    let submit_resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/pacs008")
                .header(header::CONTENT_TYPE, "application/xml")
                .body(Body::from(SINGLE_XML))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(submit_resp.status(), StatusCode::OK);
    clearing
        .accept(&PaymentKey {
            debtor: ParticipantId::new("BANKUS33").unwrap(),
            end_to_end_id: EndToEndId("E2E-1".into()),
        })
        .await
        .unwrap();

    // 2. Submit camt.056 recall -> returns camt.029 PDCR
    let camt056_xml = r#"
    <Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.056.001.12">
      <FIToFIPmtCxlReq>
        <Assgnmt>
          <Id>ASSGN-1</Id>
          <Assgnr><Agt><FinInstnId><BICFI>BANKUS33</BICFI></FinInstnId></Agt></Assgnr>
          <Assgne><Agt><FinInstnId><BICFI>BANKGB2L</BICFI></FinInstnId></Agt></Assgne>
          <CreDtTm>2026-11-29T18:15:00Z</CreDtTm>
        </Assgnmt>
        <Case>
          <Id>CASE-E2E-1</Id>
          <Cretr><Agt><FinInstnId><BICFI>BANKUS33</BICFI></FinInstnId></Agt></Cretr>
        </Case>
        <Undrlyg>
          <TxInf>
            <CxlId>CXL-1</CxlId>
            <OrgnlEndToEndId>E2E-1</OrgnlEndToEndId>
            <CxlRsnInf><Rsn><Cd>FRAD</Cd></Rsn></CxlRsnInf>
          </TxInf>
        </Undrlyg>
      </FIToFIPmtCxlReq>
    </Document>"#;
    let resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/camt056")
                .header(header::CONTENT_TYPE, "application/xml")
                .header(header::ACCEPT, "application/xml")
                .body(Body::from(camt056_xml))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    assert!(std::str::from_utf8(&body).unwrap().contains("PDCR"));

    // 3. Creditor accepts via camt.029 CNCL -> payment returned & balances restored
    let camt029_xml = r#"
    <Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.029.001.14">
      <RsltnOfInvstgtn>
        <Assgnmt>
          <Id>RES-1</Id>
          <Assgnr><Agt><FinInstnId><BICFI>BANKGB2L</BICFI></FinInstnId></Agt></Assgnr>
          <Assgne><Agt><FinInstnId><BICFI>BANKUS33</BICFI></FinInstnId></Agt></Assgne>
          <CreDtTm>2026-11-29T18:16:00Z</CreDtTm>
        </Assgnmt>
        <RslvdCase>
          <Id>CASE-E2E-1</Id>
          <Cretr><Agt><FinInstnId><BICFI>BANKUS33</BICFI></FinInstnId></Agt></Cretr>
        </RslvdCase>
        <Sts><Conf>CNCL</Conf></Sts>
      </RsltnOfInvstgtn>
    </Document>"#;
    let resp = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/camt029")
                .header(header::CONTENT_TYPE, "application/xml")
                .header(header::ACCEPT, "application/xml")
                .body(Body::from(camt029_xml))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let usd = Currency("USD".into());
    assert_eq!(
        clearing
            .balance(&ParticipantId::new("BANKUS33").unwrap(), &usd)
            .await
            .unwrap()
            .unwrap()
            .available,
        rust_decimal::Decimal::new(400, 0)
    );
    assert_eq!(
        clearing
            .balance(&ParticipantId::new("BANKGB2L").unwrap(), &usd)
            .await
            .unwrap()
            .unwrap()
            .available,
        rust_decimal::Decimal::ZERO
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore = "requires a PostgreSQL DATABASE_URL with permission to create test databases"]
async fn pacs009_transfers_liquidity_between_participants(pool: PgPool) {
    let (pool, clearing) = prefund(pool).await;
    let router = test_app(pool);

    let pacs009_xml = r#"
    <Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.009.001.13">
      <FICdtTrf>
        <GrpHdr>
          <MsgId>FI-1</MsgId>
          <CreDtTm>2026-11-29T18:20:00Z</CreDtTm>
          <NbOfTxs>1</NbOfTxs>
          <SttlmInf><SttlmMtd>CLRG</SttlmMtd></SttlmInf>
        </GrpHdr>
        <CdtTrfTxInf>
          <PmtId><EndToEndId>E2E-FI-1</EndToEndId></PmtId>
          <IntrBkSttlmAmt Ccy="USD">125.00</IntrBkSttlmAmt>
          <Dbtr><FinInstnId><BICFI>BANKUS33</BICFI></FinInstnId></Dbtr>
          <Cdtr><FinInstnId><BICFI>BANKGB2L</BICFI></FinInstnId></Cdtr>
        </CdtTrfTxInf>
      </FICdtTrf>
    </Document>"#;
    let resp = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/pacs009")
                .header(header::CONTENT_TYPE, "application/xml")
                .header(header::ACCEPT, "application/xml")
                .body(Body::from(pacs009_xml))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    assert!(std::str::from_utf8(&body).unwrap().contains("ACSC"));

    let usd = Currency("USD".into());
    assert_eq!(
        clearing
            .balance(&ParticipantId::new("BANKUS33").unwrap(), &usd)
            .await
            .unwrap()
            .unwrap()
            .available,
        rust_decimal::Decimal::new(275, 0)
    );
    assert_eq!(
        clearing
            .balance(&ParticipantId::new("BANKGB2L").unwrap(), &usd)
            .await
            .unwrap()
            .unwrap()
            .available,
        rust_decimal::Decimal::new(125, 0)
    );
}
