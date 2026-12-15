use axum::{http::StatusCode, response::Response};
use jiff::{Timestamp, civil::Date, fmt::rfc2822};
use reqwest::Client;
use rss::{ChannelBuilder, GuidBuilder, ItemBuilder};
use scraper::{Html, Selector};

pub const TITLE: &str = "red.anthropic.com";
pub const DESCRIPTION: &str = "Welcome to red.anthropic.com, the home for research from Anthropic's Frontier Red Team (and occasionally other teams at Anthropic) on what frontier AI models mean for national security. We provide evidence-based analysis about AI's implications for cybersecurity, biosecurity, and autonomous systems.";

pub async fn handler() -> Response {
    super::super::cached_xml("rss:anthropic:red", render_feed()).await
}

async fn render_feed() -> Result<String, (StatusCode, String)> {
    let client = match Client::builder()
        .user_agent("Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0")
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Client error: {e}"),
            ));
        }
    };

    let html_content = match client.get("https://red.anthropic.com").send().await {
        Ok(res) => match res.text().await {
            Ok(text) => text,
            Err(e) => {
                return Err((
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Read error: {e}"),
                ));
            }
        },
        Err(e) => {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Fetch error: {e}"),
            ));
        }
    };

    let document = Html::parse_document(&html_content);

    let date_or_note_selector = Selector::parse("div.date, a.note").unwrap();
    let title_selector = Selector::parse("h3").unwrap();
    let desc_selector = Selector::parse("div.description").unwrap();

    let mut current_date: Option<Date> = None;
    let mut items: Vec<rss::Item> = Vec::new();

    for el in document.select(&date_or_note_selector) {
        if el.value().name() == "div" {
            // "April 2026", "March 2026", etc.
            let text = el.text().collect::<String>();
            let text = text.trim();
            if let Ok(d) = Date::strptime("%d %B %Y", format!("1 {text}")) {
                current_date = Some(d);
            }
        } else {
            let Some(href) = el.value().attr("href") else {
                continue;
            };
            let link = if href.starts_with("http") {
                href.to_string()
            } else {
                format!("https://red.anthropic.com/{href}")
            };

            let Some(title) = el
                .select(&title_selector)
                .next()
                .map(|e| e.text().collect::<String>())
            else {
                continue;
            };

            let description = el
                .select(&desc_selector)
                .next()
                .map(|e| e.text().collect::<String>())
                .unwrap_or_default();

            let pub_date = current_date
                .and_then(|d| d.in_tz("UTC").ok())
                .and_then(|dt| rfc2822::to_string(&dt).ok())
                .unwrap_or_else(|| rfc2822::to_string(&Timestamp::now().in_tz("UTC").unwrap()).unwrap());

            items.push(
                ItemBuilder::default()
                    .title(Some(title))
                    .link(Some(link.clone()))
                    .description(Some(description))
                    .pub_date(Some(pub_date))
                    .guid(Some(GuidBuilder::default().value(link).build()))
                    .build(),
            );
        }
    }

    let channel = ChannelBuilder::default()
        .title(TITLE)
        .link("https://red.anthropic.com")
        .description(DESCRIPTION)
        .items(items)
        .build();

    Ok(channel.to_string())
}
