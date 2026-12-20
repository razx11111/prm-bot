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
    project_name: Option<&str>,
    project_edition: Option<&str>,
    person: Option<&str>,
    task_name: Option<&str>,
    general_query: Option<&str>,
) -> Result<Vec<String>, Box<google_sheets4::Error>> {
    let range = "Form Responses 1";
    let result = hub
        .spreadsheets()
        .values_get(spreadsheet_id, range)
        .doit()
        .await
        .map_err(Box::new)?;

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
        } else if h_lower.contains("in cadrul proiectului") || h_lower.contains("în cadrul proiectului") {
            project_col = Some(idx);
        } else if h_lower.contains("tip de task") || h_lower.contains("task") {
            task_col = Some(idx);
        } else if h_lower == "feedback:" || h_lower == "feedback" || (h_lower.contains("feedback") && !h_lower.contains("persoana")) {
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

    Ok(feedbacks)
}

pub async fn fetch_column_counts_since(
    hub: &SheetsHub,
    spreadsheet_id: &str,
    header_substring: &str,
    since_row_idx: usize,
) -> Result<(BTreeMap<String, usize>, usize), Box<google_sheets4::Error>> {
    let range = "Form Responses 1";
    let result = hub
        .spreadsheets()
        .values_get(spreadsheet_id, range)
        .doit()
        .await
        .map_err(Box::new)?;

    let mut counts = BTreeMap::new();

    let row_values = match result.1.values {
        Some(rows) => rows,
        None => return Ok((counts, 0)),
    };

    let total_rows = row_values.len();
    if total_rows <= 1 {
        return Ok((counts, total_rows.saturating_sub(1)));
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
        None => return Ok((counts, total_rows - 1)),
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

    Ok((counts, total_rows - 1))
}

pub async fn fetch_project_edition_counts_since(
    hub: &SheetsHub,
    spreadsheet_id: &str,
    since_row_idx: usize,
) -> Result<(BTreeMap<(String, String), usize>, usize), Box<google_sheets4::Error>> {
    let range = "Form Responses 1";
    let result = hub
        .spreadsheets()
        .values_get(spreadsheet_id, range)
        .doit()
        .await
        .map_err(Box::new)?;

    let mut counts = BTreeMap::new();

    let row_values = match result.1.values {
        Some(rows) => rows,
        None => return Ok((counts, 0)),
    };

    let total_rows = row_values.len();
    if total_rows <= 1 {
        return Ok((counts, total_rows.saturating_sub(1)));
    }

    let headers: Vec<String> = row_values[0]
        .iter()
        .map(value_to_string)
        .collect();

    let mut project_col = None;
    let mut edition_col = None;

    for (idx, header) in headers.iter().enumerate() {
        let h_lower = header.to_lowercase();
        if h_lower.contains("in cadrul proiectului") || h_lower.contains("în cadrul proiectului") {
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

    Ok((counts, total_rows - 1))
}

#[derive(Debug, Clone)]
pub struct FeedbackRow {
    pub person: String,
    pub edition: String,
    pub project: String,
    pub feedback: String,
    pub timestamp: String,
}

pub async fn fetch_all_feedback_rows(
    hub: &SheetsHub,
    spreadsheet_id: &str,
) -> Result<Vec<FeedbackRow>, Box<google_sheets4::Error>> {
    let range = "Form Responses 1";
    let result = hub
        .spreadsheets()
        .values_get(spreadsheet_id, range)
        .doit()
        .await
        .map_err(Box::new)?;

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
        } else if h_lower.contains("in cadrul proiectului") || h_lower.contains("în cadrul proiectului") {
            project_col = Some(idx);
        } else if h_lower == "feedback:" || h_lower == "feedback" || (h_lower.contains("feedback") && !h_lower.contains("persoana")) {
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

    Ok(rows)
}

pub async fn start_feedback_notifier(
    http: std::sync::Arc<poise::serenity_prelude::Http>,
    hub: std::sync::Arc<SheetsHub>,
    spreadsheet_id: String,
    channel_id: poise::serenity_prelude::ChannelId,
) {
    let poll_interval_secs = std::env::var("POLL_INTERVAL_SECS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(60);

    println!(
        "Feedback notifier started for channel {} (polling every {}s)...",
        channel_id, poll_interval_secs
    );

    let mut last_seen_count = match fetch_all_feedback_rows(&hub, &spreadsheet_id).await {
        Ok(rows) => rows.len(),
        Err(e) => {
            eprintln!("Initial feedback fetch failed: {:?}", e);
            0
        }
    };

    loop {
        tokio::time::sleep(tokio::time::Duration::from_secs(poll_interval_secs)).await;

        match fetch_all_feedback_rows(&hub, &spreadsheet_id).await {
            Ok(current_rows) => {
                let current_count = current_rows.len();

                if current_count > last_seen_count {
                    for row in &current_rows[last_seen_count..current_count] {
                        let time_str = if row.timestamp.trim().is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", row.timestamp.trim())
                        };
                        let msg = format!(
                            "🔔 **Feedback Nou Primit!**{}\n**Persoana:** {}\n**Proiect:** {} ({})\n**Feedback:**\n> {}",
                            time_str, row.person, row.project, row.edition, row.feedback
                        );
                        if let Err(e) = channel_id.say(&http, &msg).await {
                            eprintln!(
                                "Failed to send feedback notification to channel {}: {:?}. (Ensure bot has 'View Channel' and 'Send Messages' permissions in that channel!)",
                                channel_id, e
                            );
                        }
                    }
                    last_seen_count = current_count;
                } else if current_count < last_seen_count {
                    last_seen_count = current_count;
                }
            }
            Err(e) => {
                eprintln!("Error polling feedback from Google Sheets: {:?}", e);
            }
        }
    }
}
