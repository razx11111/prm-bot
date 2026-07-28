mod commands;
mod sheets;
mod types;

use google_sheets4::{hyper_rustls, yup_oauth2, Sheets};
use poise::serenity_prelude as serenity;
use std::env;
use types::Data;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    rustls::crypto::ring::default_provider()
        .install_default()
        .expect("Failed to install rustls crypto provider");

    dotenvy::dotenv().ok();

    let spreadsheet_id = env::var("SPREADSHEET_ID")
        .expect("SPREADSHEET_ID must be set in .env");
    let key_path = env::var("GOOGLE_APPLICATION_CREDENTIALS")
        .expect("GOOGLE_APPLICATION_CREDENTIALS must be set in .env");
    let token = env::var("BOT_TOKEN")
        .expect("BOT_TOKEN must be set in .env");

    let secret = yup_oauth2::read_service_account_key(key_path).await?;
    let auth = yup_oauth2::ServiceAccountAuthenticator::builder(secret)
        .build()
        .await?;

    let connector = hyper_rustls::HttpsConnectorBuilder::new()
        .with_native_roots()?
        .https_or_http()
        .enable_http1()
        .build();

    let client = hyper_util::client::legacy::Client::builder(
        hyper_util::rt::TokioExecutor::new()
    )
    .build(connector);

    let hub = Sheets::new(client, auth);

    let options = poise::FrameworkOptions {
        commands: vec![
            commands::lspe(),
            commands::lspr(),
            commands::ls(),
            commands::choose(),
        ],
        ..Default::default()
    };

    let framework = poise::Framework::builder()
        .options(options)
        .setup(move |ctx, _ready, framework| {
            Box::pin(async move {
                poise::builtins::register_globally(ctx, &framework.options().commands).await?;
                println!("Discord bot online and slash commands registered globally!");
                Ok(Data {
                    hub,
                    spreadsheet_id,
                })
            })
        })
        .build();

    let intents = serenity::GatewayIntents::non_privileged();
    let mut discord_client = serenity::ClientBuilder::new(token, intents)
        .framework(framework)
        .await?;

    discord_client.start().await?;

    Ok(())
}