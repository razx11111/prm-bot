use google_sheets4::{hyper_rustls, Sheets};

pub type SheetsHub = Sheets<hyper_rustls::HttpsConnector<hyper_util::client::legacy::connect::HttpConnector>>;

pub struct Data {
    pub hub: SheetsHub,
    pub spreadsheet_id: String,
}

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Context<'a> = poise::Context<'a, Data, Error>;
