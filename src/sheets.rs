use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs8::DecodePrivateKey;
use rsa::sha2::Sha256;
use rsa::PrivateKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use worker::wasm_bindgen::JsValue;
use worker::{Date, Fetch, Headers, Method, Request, RequestInit};

fn default_token_uri() -> String {
    "https://oauth2.googleapis.com/token".to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServiceAccountKey {
    pub client_email: String,
    pub private_key: String,
    #[serde(default = "default_token_uri")]
    pub token_uri: String,
}

#[derive(Serialize)]
struct JwtHeader<'a> {
    alg: &'a str,
    typ: &'a str,
}

#[derive(Serialize)]
struct JwtClaims<'a> {
    iss: &'a str,
    scope: &'a str,
    aud: &'a str,
    iat: u64,
    exp: u64,
}

#[derive(Deserialize)]
struct OAuthTokenResponse {
    access_token: String,
}

#[derive(Deserialize)]
struct ValueRange {
    #[serde(default)]
    values: Option<Vec<Vec<serde_json::Value>>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedbackRow {
    pub person: String,
    pub edition: String,
    pub project: String,
    pub feedback: String,
    pub timestamp: String,
}

/// Build and sign an RS256 JWT assertion for a Google Service Account.
pub fn create_google_jwt(sa: &ServiceAccountKey, now_secs: u64) -> Result<String, String> {
    let header = JwtHeader {
        alg: "RS256",
        typ: "JWT",
    };
    let claims = JwtClaims {
        iss: &sa.client_email,
        scope: "https://www.googleapis.com/auth/spreadsheets.readonly",
        aud: &sa.token_uri,
        iat: now_secs,
        exp: now_secs + 3600,
    };

    let header_json = serde_json::to_vec(&header).map_err(|e| format!("JWT header error: {e}"))?;
    let claims_json = serde_json::to_vec(&claims).map_err(|e| format!("JWT claims error: {e}"))?;

    let header_b64 = URL_SAFE_NO_PAD.encode(header_json);
    let claims_b64 = URL_SAFE_NO_PAD.encode(claims_json);
    let signing_input = format!("{header_b64}.{claims_b64}");

    let key = if sa.private_key.contains("BEGIN RSA PRIVATE KEY") {
        PrivateKey::from_pkcs1_pem(&sa.private_key)
            .map_err(|e| format!("Failed to parse PKCS#1 private key: {e}"))?
    } else {
        PrivateKey::from_pkcs8_pem(&sa.private_key)
            .map_err(|e| format!("Failed to parse PKCS#8 private key: {e}"))?
    };

    let signature = key
        .pkcs1v15_sign::<Sha256>(signing_input.as_bytes())
        .map_err(|e| format!("Failed to sign JWT: {e}"))?;
    let sig_b64 = URL_SAFE_NO_PAD.encode(signature);

    Ok(format!("{signing_input}.{sig_b64}"))
}

/// Exchange a Google Service Account JSON key for an OAuth2 access token,
/// caching the token in Workers KV for 55 minutes when available.
pub async fn get_google_access_token(
    credentials_json: &str,
    kv: Option<&worker::kv::KvStore>,
) -> Result<String, String> {
    if let Some(store) = kv
        && let Ok(Some(cached)) = store.get("google_access_token").text().await
        && !cached.is_empty()
    {
        return Ok(cached);
    }

    let sa: ServiceAccountKey = serde_json::from_str(credentials_json)
        .map_err(|e| format!("Invalid GOOGLE_APPLICATION_CREDENTIALS JSON: {e}"))?;

    let now_secs = Date::now().as_millis() / 1000;
    let jwt = create_google_jwt(&sa, now_secs)?;

    let headers = Headers::new();
    headers
        .set("Content-Type", "application/x-www-form-urlencoded")
        .map_err(|e| format!("Header error: {e:?}"))?;

    let body = format!(
        "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion={jwt}"
    );

    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_headers(headers)
        .with_body(Some(JsValue::from_str(&body)));

    let req = Request::new_with_init(&sa.token_uri, &init)
        .map_err(|e| format!("OAuth request build error: {e:?}"))?;
    let mut resp = Fetch::Request(req)
        .send()
        .await
        .map_err(|e| format!("OAuth fetch error: {e:?}"))?;

    let status = resp.status_code();
    let text = resp
        .text()
        .await
        .map_err(|e| format!("OAuth response read error: {e:?}"))?;

    if !(200..=299).contains(&status) {
        return Err(format!("Google OAuth error ({status}): {text}"));
    }

    let parsed: OAuthTokenResponse =
        serde_json::from_str(&text).map_err(|e| format!("OAuth JSON parse error: {e}"))?;

    if let Some(store) = kv
        && let Ok(put) = store.put("google_access_token", &parsed.access_token)
    {
        let _ = put.expiration_ttl(3300).execute().await;
    }

    Ok(parsed.access_token)
}

/// Fetch all rows from `"Form Responses 1"` via Google Sheets REST API v4.
pub async fn fetch_sheet_rows(
    access_token: &str,
    spreadsheet_id: &str,
) -> Result<Vec<Vec<serde_json::Value>>, String> {
    let url = format!(
        "https://sheets.googleapis.com/v4/spreadsheets/{}/values/Form%20Responses%201",
        spreadsheet_id.trim()
    );

    let headers = Headers::new();
    headers
        .set("Authorization", &format!("Bearer {access_token}"))
        .map_err(|e| format!("Header error: {e:?}"))?;

    let mut init = RequestInit::new();
    init.with_method(Method::Get).with_headers(headers);

    let req = Request::new_with_init(&url, &init)
        .map_err(|e| format!("Sheets request build error: {e:?}"))?;
    let mut resp = Fetch::Request(req)
        .send()
        .await
        .map_err(|e| format!("Sheets fetch error: {e:?}"))?;

    let status = resp.status_code();
    let text = resp
        .text()
        .await
        .map_err(|e| format!("Sheets response read error: {e:?}"))?;

    if !(200..=299).contains(&status) {
        return Err(format!("Google Sheets API error ({status}): {text}"));
    }

    let vr: ValueRange =
        serde_json::from_str(&text).map_err(|e| format!("Sheets JSON parse error: {e}"))?;

    Ok(vr.values.unwrap_or_default())
}

pub fn value_to_string(val: &serde_json::Value) -> String {
    match val {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

pub fn parse_feedbacks(
    row_values: &[Vec<serde_json::Value>],
    project_name: Option<&str>,
    project_edition: Option<&str>,
    person: Option<&str>,
    task_name: Option<&str>,
    general_query: Option<&str>,
) -> Vec<String> {
    if row_values.is_empty() {
        return Vec::new();
    }

    let headers: Vec<String> = row_values[0].iter().map(value_to_string).collect();

    let mut person_col = None;
    let mut edition_col = None;
    let mut project_col = None;
    let mut task_col = None;
    let mut feedback_text_col = None;

    for (idx, header) in headers.iter().enumerate() {
        let h_lower = header.to_lowercase();
        if h_lower.contains("feedback pentru persoana") || h_lower.contains("feedback pentru") {
            person_col = Some(idx);
        } else if h_lower.contains("editia") || h_lower.contains("ediția") {
            edition_col = Some(idx);
        } else if h_lower.contains("in cadrul proiectului")
            || h_lower.contains("în cadrul proiectului")
        {
            project_col = Some(idx);
        } else if h_lower.contains("tip de task") || h_lower.contains("task") {
            task_col = Some(idx);
        } else if h_lower == "feedback:"
            || h_lower == "feedback"
            || (h_lower.contains("feedback") && !h_lower.contains("persoana"))
        {
            feedback_text_col = Some(idx);
        }
    }

    let person_idx = person_col.unwrap_or(1);
    let edition_idx = edition_col.unwrap_or(2);
    let project_idx = project_col.unwrap_or(3);
    let task_idx = task_col.unwrap_or(4);
    let feedback_idx = feedback_text_col.unwrap_or(5);

    let get_cell = |row: &[serde_json::Value], idx: usize| -> String {
        row.get(idx).map(value_to_string).unwrap_or_default()
    };

    let mut feedbacks = Vec::new();

    let has_specific_filters = project_name.is_some_and(|s| !s.trim().is_empty())
        || project_edition.is_some_and(|s| !s.trim().is_empty())
        || person.is_some_and(|s| !s.trim().is_empty())
        || task_name.is_some_and(|s| !s.trim().is_empty());

    for row in row_values.iter().skip(1) {
        if has_specific_filters {
            if let Some(p_name) = project_name {
                let p_trim = p_name.trim();
                if !p_trim.is_empty() {
                    let cell_val = get_cell(row, project_idx);
                    if !cell_val.to_lowercase().contains(&p_trim.to_lowercase()) {
                        continue;
                    }
                }
            }

            if let Some(p_edition) = project_edition {
                let e_trim = p_edition.trim();
                if !e_trim.is_empty() {
                    let cell_val = get_cell(row, edition_idx);
                    if !cell_val.to_lowercase().contains(&e_trim.to_lowercase()) {
                        continue;
                    }
                }
            }

            if let Some(p_person) = person {
                let pers_trim = p_person.trim();
                if !pers_trim.is_empty() {
                    let cell_val = get_cell(row, person_idx);
                    if !cell_val.to_lowercase().contains(&pers_trim.to_lowercase()) {
                        continue;
                    }
                }
            }

            if let Some(p_task) = task_name {
                let t_trim = p_task.trim();
                if !t_trim.is_empty() {
                    let cell_val = get_cell(row, task_idx);
                    if !cell_val.to_lowercase().contains(&t_trim.to_lowercase()) {
                        continue;
                    }
                }
            }
        } else if let Some(gen_q) = general_query {
            let q_trim = gen_q.trim();
            if !q_trim.is_empty() {
                let q_lower = q_trim.to_lowercase();
                let mut matched = false;
                for (idx, cell) in row.iter().enumerate() {
                    if idx == feedback_idx {
                        continue;
                    }
                    let cell_str = value_to_string(cell);
                    if cell_str.to_lowercase().contains(&q_lower) {
                        matched = true;
                        break;
                    }
                }
                if !matched {
                    continue;
                }
            }
        }

        let feedback_text = get_cell(row, feedback_idx);

        if !feedback_text.trim().is_empty() {
            feedbacks.push(feedback_text);
        }
    }

    feedbacks
}

pub fn parse_column_counts_since(
    row_values: &[Vec<serde_json::Value>],
    header_substring: &str,
    since_row_idx: usize,
) -> (BTreeMap<String, usize>, usize) {
    let mut counts = BTreeMap::new();

    let total_rows = row_values.len();
    if total_rows <= 1 {
        return (counts, total_rows.saturating_sub(1));
    }

    let headers: Vec<String> = row_values[0].iter().map(value_to_string).collect();

    let mut target_col = None;
    for (idx, header) in headers.iter().enumerate() {
        if header
            .to_lowercase()
            .contains(&header_substring.to_lowercase())
        {
            target_col = Some(idx);
            break;
        }
    }

    let col_idx = match target_col {
        Some(idx) => idx,
        None => return (counts, total_rows - 1),
    };

    let start_skip = if since_row_idx >= total_rows - 1 {
        total_rows
    } else {
        std::cmp::max(1, since_row_idx + 1)
    };

    for row in row_values.iter().skip(start_skip) {
        if let Some(cell) = row.get(col_idx) {
            let val = value_to_string(cell);
            let val_trimmed = val.trim();
            if val_trimmed.to_lowercase().contains("departamentul it") {
                continue;
            }
            if !val_trimmed.is_empty() {
                *counts.entry(val_trimmed.to_string()).or_insert(0) += 1;
            }
        }
    }

    (counts, total_rows - 1)
}

pub fn parse_project_edition_counts_since(
    row_values: &[Vec<serde_json::Value>],
    since_row_idx: usize,
) -> (BTreeMap<(String, String), usize>, usize) {
    let mut counts = BTreeMap::new();

    let total_rows = row_values.len();
    if total_rows <= 1 {
        return (counts, total_rows.saturating_sub(1));
    }

    let headers: Vec<String> = row_values[0].iter().map(value_to_string).collect();

    let mut project_col = None;
    let mut edition_col = None;

    for (idx, header) in headers.iter().enumerate() {
        let h_lower = header.to_lowercase();
        if h_lower.contains("in cadrul proiectului")
            || h_lower.contains("în cadrul proiectului")
        {
            project_col = Some(idx);
        } else if h_lower.contains("editia") || h_lower.contains("ediția") {
            edition_col = Some(idx);
        }
    }

    let p_idx = project_col.unwrap_or(3);
    let e_idx = edition_col.unwrap_or(2);

    let get_cell = |row: &[serde_json::Value], idx: usize| -> String {
        row.get(idx).map(value_to_string).unwrap_or_default()
    };

    let start_skip = if since_row_idx >= total_rows - 1 {
        total_rows
    } else {
        std::cmp::max(1, since_row_idx + 1)
    };

    for row in row_values.iter().skip(start_skip) {
        let project = get_cell(row, p_idx);
        let edition = get_cell(row, e_idx);

        let p_trimmed = project.trim();
        let e_trimmed = edition.trim();

        if p_trimmed.to_lowercase().contains("departamentul it") {
            continue;
        }

        if !p_trimmed.is_empty() || !e_trimmed.is_empty() {
            let key = (p_trimmed.to_string(), e_trimmed.to_string());
            *counts.entry(key).or_insert(0) += 1;
        }
    }

    (counts, total_rows - 1)
}

pub fn parse_all_feedback_rows(row_values: &[Vec<serde_json::Value>]) -> Vec<FeedbackRow> {
    if row_values.is_empty() {
        return Vec::new();
    }

    let headers: Vec<String> = row_values[0].iter().map(value_to_string).collect();

    let mut person_col = None;
    let mut edition_col = None;
    let mut project_col = None;
    let mut feedback_text_col = None;
    let mut timestamp_col = None;

    for (idx, header) in headers.iter().enumerate() {
        let h_lower = header.to_lowercase();
        if h_lower.contains("feedback pentru persoana") || h_lower.contains("feedback pentru") {
            person_col = Some(idx);
        } else if h_lower.contains("editia") || h_lower.contains("ediția") {
            edition_col = Some(idx);
        } else if h_lower.contains("in cadrul proiectului")
            || h_lower.contains("în cadrul proiectului")
        {
            project_col = Some(idx);
        } else if h_lower == "feedback:"
            || h_lower == "feedback"
            || (h_lower.contains("feedback") && !h_lower.contains("persoana"))
        {
            feedback_text_col = Some(idx);
        } else if h_lower.contains("timestamp") || h_lower.contains("marcaj temporal") {
            timestamp_col = Some(idx);
        }
    }

    let person_idx = person_col.unwrap_or(1);
    let edition_idx = edition_col.unwrap_or(2);
    let project_idx = project_col.unwrap_or(3);
    let feedback_idx = feedback_text_col.unwrap_or(4);
    let timestamp_idx = timestamp_col.unwrap_or(0);

    let get_cell = |row: &[serde_json::Value], idx: usize| -> String {
        row.get(idx).map(value_to_string).unwrap_or_default()
    };

    let mut rows = Vec::new();
    for row in row_values.iter().skip(1) {
        let feedback_text = get_cell(row, feedback_idx);
        if feedback_text.trim().is_empty() {
            continue;
        }

        rows.push(FeedbackRow {
            person: get_cell(row, person_idx),
            edition: get_cell(row, edition_idx),
            project: get_cell(row, project_idx),
            feedback: feedback_text,
            timestamp: get_cell(row, timestamp_idx),
        });
    }

    rows
}
