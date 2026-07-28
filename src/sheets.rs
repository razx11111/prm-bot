use crate::types::SheetsHub;
use std::collections::BTreeMap;

pub fn value_to_string(val: &serde_json::Value) -> String {
    match val {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

pub async fn fetch_feedbacks(
    hub: &SheetsHub,
    spreadsheet_id: &str,
    query: &str,
) -> Result<Vec<String>, google_sheets4::Error> {
    let range = "Form Responses 1";
    let result = hub
        .spreadsheets()
        .values_get(spreadsheet_id, range)
        .doit()
        .await?;

    let row_values = match result.1.values {
        Some(rows) => rows,
        None => return Ok(Vec::new()),
    };

    if row_values.is_empty() {
        return Ok(Vec::new());
    }

    let headers: Vec<String> = row_values[0]
        .iter()
        .map(value_to_string)
        .collect();

    let mut feedback_type_col = 1;
    let mut feedback_text_col = 2;
    let mut timestamp_col = 0;

    for (idx, header) in headers.iter().enumerate() {
        let h_lower = header.to_lowercase();
        if h_lower.contains("feedback pentru") {
            feedback_type_col = idx;
        } else if h_lower == "feedback:" || h_lower == "feedback" {
            feedback_text_col = idx;
        } else if h_lower.contains("timestamp") || h_lower.contains("marcaj temporal") {
            timestamp_col = idx;
        }
    }

    let query_trimmed = query.trim();
    let (type_filter, target_filter) = match query_trimmed.split_once('?') {
        Some((t, target)) => (Some(t.trim()), Some(target.trim())),
        None => {
            let q_lower = query_trimmed.to_lowercase();
            if q_lower == "persoana" || q_lower == "proiect" || q_lower == "general" || q_lower == "echipa" {
                (Some(query_trimmed), None)
            } else {
                (None, Some(query_trimmed))
            }
        }
    };

    let target_filter_normalized = target_filter.map(|t| t.to_lowercase().replace(' ', ""));

    let mut feedbacks = Vec::new();

    for row in row_values.iter().skip(1) {
        if let Some(t_filter) = type_filter {
            let row_type = row
                .get(feedback_type_col)
                .map(value_to_string)
                .unwrap_or_default();

            if !row_type.to_lowercase().eq(&t_filter.to_lowercase()) {
                continue;
            }
        }

        if let Some(ref target_norm) = target_filter_normalized {
            let mut target_matched = false;
            for (idx, cell) in row.iter().enumerate() {
                if idx == feedback_type_col || idx == feedback_text_col || idx == timestamp_col {
                    continue;
                }
                let cell_str = value_to_string(cell);
                let cell_norm = cell_str.to_lowercase().replace(' ', "");
                if !cell_norm.is_empty() && cell_norm.contains(target_norm) {
                    target_matched = true;
                    break;
                }
            }
            if !target_matched {
                continue;
            }
        }

        let feedback_text = row
            .get(feedback_text_col)
            .map(value_to_string)
            .unwrap_or_default();

        if !feedback_text.trim().is_empty() {
            feedbacks.push(feedback_text);
        }
    }

    Ok(feedbacks)
}

pub async fn fetch_column_counts(
    hub: &SheetsHub,
    spreadsheet_id: &str,
    header_substring: &str,
) -> Result<BTreeMap<String, usize>, google_sheets4::Error> {
    let range = "Form Responses 1";
    let result = hub
        .spreadsheets()
        .values_get(spreadsheet_id, range)
        .doit()
        .await?;

    let mut counts = BTreeMap::new();

    let row_values = match result.1.values {
        Some(rows) => rows,
        None => return Ok(counts),
    };

    if row_values.is_empty() {
        return Ok(counts);
    }

    let headers: Vec<String> = row_values[0]
        .iter()
        .map(value_to_string)
        .collect();

    let mut target_col = None;
    for (idx, header) in headers.iter().enumerate() {
        if header.to_lowercase().contains(&header_substring.to_lowercase()) {
            target_col = Some(idx);
            break;
        }
    }

    let col_idx = match target_col {
        Some(idx) => idx,
        None => return Ok(counts),
    };

    for row in row_values.iter().skip(1) {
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

    Ok(counts)
}
