use google_sheets4::{hyper_rustls, Sheets};
use std::sync::Arc;

pub type SheetsHub = Sheets<hyper_rustls::HttpsConnector<hyper_util::client::legacy::connect::HttpConnector>>;

pub struct Data {
    pub hub: Arc<SheetsHub>,
    pub spreadsheet_id: String,
}

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Context<'a> = poise::Context<'a, Data, Error>;
