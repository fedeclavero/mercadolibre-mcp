use std::collections::{HashMap, HashSet};
use std::io::Write;

use anyhow::{Context, Result, bail};
use caseless::default_case_fold_str;
use clap::Args;
use futures_util::{StreamExt, TryStreamExt, stream};
use serde::Deserialize;
use serde_json::{Value, json};
use tempfile::NamedTempFile;

use crate::client::{Api, segment};
use crate::state;
use crate::workflows::{bulk_body, bulk_entries, listing_query, seller_id};

const PAGE_SIZE: i64 = 100;
const BATCH_SIZE: usize = 20;
const CONCURRENT_BATCHES: usize = 3;
const DEFAULT_SAMPLE: usize = 10;
// The API also removes envelope fields unless they are selected explicitly.
const AUDIT_FIELDS: &str = "id,status_code,body.id,body.seller_id,body.title,body.status,body.price,body.currency_id,body.available_quantity";

#[derive(Args, Deserialize)]
#[serde(default)]
pub(crate) struct AuditOptions {
    /// Estado de las publicaciones. Usá all para incluir todos los estados.
    #[arg(long, default_value = "active")]
    status: String,
    /// Incluye títulos que contienen este texto.
    #[arg(long)]
    title_contains: Option<String>,
    /// Incluye publicaciones con stock menor a este valor.
    #[arg(long)]
    stock_below: Option<u64>,
    /// Cantidad máxima de coincidencias que aparecen en el resumen (0 a 50).
    #[arg(long, default_value_t = DEFAULT_SAMPLE)]
    sample_limit: usize,
    /// Guarda todas las coincidencias en un CSV local.
    #[arg(long)]
    export_csv: bool,
}

impl Default for AuditOptions {
    fn default() -> Self {
        Self {
            status: "active".into(),
            title_contains: None,
            stock_below: None,
            sample_limit: DEFAULT_SAMPLE,
            export_csv: false,
        }
    }
}

pub(crate) async fn audit(api: &Api, options: AuditOptions, local_files: bool) -> Result<Value> {
    if options.sample_limit > 50 {
        bail!("sample_limit debe estar entre 0 y 50.");
    }
    if options.export_csv && !local_files {
        bail!("La exportación CSV está disponible en la CLI local y en MCP por stdio.");
    }
    let status = match options.status.as_str() {
        "all" => None,
        "active" | "paused" | "closed" | "under_review" | "inactive" | "payment_required" => {
            Some(options.status.as_str())
        }
        _ => bail!(
            "Estado inválido. Usá active, paused, closed, under_review, inactive, payment_required o all."
        ),
    };
    let keyword = options
        .title_contains
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(default_case_fold_str);
    let seller = seller_id(api).await?;
    let mut report = if options.export_csv {
        let mut file = tempfile::Builder::new()
            .prefix("catalogo-")
            .suffix(".csv")
            .tempfile_in(state::ensure_state_dir()?)?;
        state::restrict(file.path(), 0o600)?;
        file.write_all("\u{feff}".as_bytes())?;
        let mut writer = csv::Writer::from_writer(file);
        writer.write_record([
            "item_id",
            "title",
            "status",
            "price",
            "currency_id",
            "available_quantity",
        ])?;
        Some(writer)
    } else {
        None
    };
    let path = format!("/users/{seller}/items/search");
    let mut cursor: Option<String> = None;
    let mut reported_total = None;
    let mut seen = HashSet::new();
    let mut sample = Vec::new();
    let mut failed_sample = Vec::new();
    let mut failed = 0;
    let mut matched = 0;

    loop {
        let page = api
            .get(
                &path,
                listing_query(PAGE_SIZE, 0, status, true, cursor.as_deref())?,
            )
            .await?;
        if cursor.is_none() {
            reported_total = page["paging"]["total"].as_u64();
        }
        if page.is_null() || page.get("results").is_some_and(Value::is_null) {
            break;
        }
        let results = page["results"]
            .as_array()
            .context("La API devolvió una página de publicaciones inválida.")?;
        if results.is_empty() {
            break;
        }
        cursor = Some(
            page["scroll_id"]
                .as_str()
                .filter(|id| !id.is_empty())
                .context("La API devolvió publicaciones sin cursor. Reintentá la auditoría.")?
                .to_owned(),
        );
        let mut ids = Vec::new();
        for item in results {
            let id = segment(
                item.as_str()
                    .context("La API devolvió un ID de publicación inválido.")?,
            )?;
            if seen.insert(id.to_owned()) {
                ids.push(id);
            }
        }
        if ids.is_empty() {
            bail!("La paginación de Mercado Libre dejó de avanzar. Reintentá la auditoría.");
        }

        let mut jobs = Vec::new();
        for batch in ids.chunks(BATCH_SIZE) {
            jobs.push(async move {
                bulk_entries(api, batch, Some(AUDIT_FIELDS))
                    .await
                    .map(|entries| (batch, entries))
            });
        }
        let batches: Vec<_> = stream::iter(jobs)
            .buffered(CONCURRENT_BATCHES)
            .try_collect::<Vec<_>>()
            .await?;
        for (batch, entries) in batches {
            let by_id: HashMap<_, _> = entries
                .iter()
                .filter_map(|entry| {
                    let item = bulk_body(entry)?;
                    let id = item["id"].as_str()?;
                    (item["seller_id"].as_i64() == Some(seller)
                        && entry
                            .get("id")
                            .is_none_or(|outer_id| outer_id.as_str() == Some(id)))
                    .then_some((id, item))
                })
                .collect();
            for id in batch {
                let row = by_id.get(id).and_then(|item| {
                    let title = item["title"].as_str()?;
                    let stock = item["available_quantity"].as_u64();
                    if options.stock_below.is_some() && stock.is_none() {
                        return None;
                    }
                    Some((*item, title, stock))
                });
                let Some((item, title, stock)) = row else {
                    failed += 1;
                    if failed_sample.len() < DEFAULT_SAMPLE {
                        failed_sample.push((*id).to_owned());
                    }
                    continue;
                };
                if keyword
                    .as_ref()
                    .is_some_and(|text| !default_case_fold_str(title).contains(text))
                    || options
                        .stock_below
                        .zip(stock)
                        .is_some_and(|(limit, current)| current >= limit)
                {
                    continue;
                }
                matched += 1;
                let status = item["status"].as_str().unwrap_or_default();
                let currency = item["currency_id"].as_str().unwrap_or_default();
                if sample.len() < options.sample_limit {
                    sample.push(json!({"item_id": id, "title": title, "status": status,
                        "price": item["price"], "currency_id": currency, "available_quantity": stock}));
                }
                if let Some(writer) = &mut report {
                    let price = item["price"]
                        .as_number()
                        .map(ToString::to_string)
                        .unwrap_or_default();
                    let stock = stock.map(|value| value.to_string()).unwrap_or_default();
                    writer.write_record([
                        *id,
                        &spreadsheet_text(title),
                        &spreadsheet_text(status),
                        &price,
                        &spreadsheet_text(currency),
                        &stock,
                    ])?;
                }
            }
        }
    }

    let complete = failed == 0 && reported_total.is_none_or(|total| total <= seen.len() as u64);
    let mut result = json!({
        "complete": complete, "status": options.status, "scanned": seen.len(),
        "reviewed": seen.len() - failed, "matched": matched, "sample": sample,
        "failed": failed, "failed_sample": failed_sample, "reported_total": reported_total,
    });
    if let Some(writer) = report {
        let file: NamedTempFile = writer.into_inner()?;
        let path = file.into_temp_path().keep()?;
        result["csv_path"] = json!(path.to_string_lossy());
    }
    Ok(result)
}

fn spreadsheet_text(value: &str) -> std::borrow::Cow<'_, str> {
    if value.starts_with(['\t', '\r', '\n'])
        || value
            .trim_start()
            .starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
    {
        format!("'{value}").into()
    } else {
        value.into()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::{Json, Router, extract::Query, routing::get};

    use super::*;

    #[tokio::test]
    async fn scans_past_one_thousand_and_reports_missing_items() -> Result<()> {
        let pages = Arc::new(AtomicUsize::new(0));
        let batches = Arc::new(AtomicUsize::new(0));
        let page_count = pages.clone();
        let batch_count = batches.clone();
        let server = Router::new()
            .route("/users/me", get(|| async { Json(json!({"id": 123})) }))
            .route(
                "/users/123/items/search",
                get(move |Query(query): Query<HashMap<String, String>>| {
                    let index = page_count.fetch_add(1, Ordering::Relaxed);
                    async move {
                        assert_eq!(query["search_type"], "scan");
                        assert_eq!(query["limit"], "100");
                        assert_eq!(query["status"], "active");
                        assert!(!query.contains_key("offset"));
                        assert_eq!(
                            query.get("scroll_id").map(String::as_str),
                            (index > 0).then_some("cursor")
                        );
                        if index == 11 {
                            return Json(Value::Null);
                        }
                        let ids: Vec<_> = (index * 100..((index + 1) * 100).min(1001))
                            .map(|number| format!("MLA{number}"))
                            .collect();
                        Json(json!({"results":ids, "scroll_id":"cursor", "paging":{"total":1001}}))
                    }
                }),
            )
            .route(
                "/items/bulk",
                get(move |Query(query): Query<HashMap<String, String>>| {
                    batch_count.fetch_add(1, Ordering::Relaxed);
                    async move {
                        let fields: HashSet<_> = query["attributes"].split(',').collect();
                        for field in [
                            "id",
                            "status_code",
                            "body.id",
                            "body.seller_id",
                            "body.available_quantity",
                        ] {
                            assert!(fields.contains(field));
                        }
                        let ids: Vec<_> = query["ids"].split(',').collect();
                        assert!(ids.len() <= 20);
                        let items: Vec<_> = ids.into_iter().rev().map(|id| {
                        let number: usize = id[3..].parse().unwrap();
                        if number == 1 {
                            return json!({"id":id, "status_code":404, "body":{}});
                        }
                        let stock = if number.is_multiple_of(100) { 2 } else { 3 };
                        json!({"id":id, "status_code":200, "body":{
                            "id":id, "seller_id":123, "title":"Café Straße", "status":"active",
                            "price":200, "currency_id":"ARS", "available_quantity":stock,
                        }})
                    }).collect();
                        Json(json!(items))
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let api = Api::mock(&format!("http://{}", listener.local_addr()?), "fake");
        let worker = tokio::spawn(async move { axum::serve(listener, server).await });

        let response = audit(
            &api,
            AuditOptions {
                stock_below: Some(3),
                title_contains: Some("STRASSE".into()),
                sample_limit: 2,
                ..AuditOptions::default()
            },
            true,
        )
        .await;
        worker.abort();
        let response = response?;
        assert_eq!(response["scanned"], 1001);
        assert_eq!(response["reviewed"], 1000);
        assert_eq!(response["matched"], 11);
        assert_eq!(response["failed"], 1);
        assert_eq!(response["failed_sample"], json!(["MLA1"]));
        assert_eq!(response["complete"], false);
        assert_eq!(response["sample"].as_array().unwrap().len(), 2);
        assert_eq!(response["sample"][0]["item_id"], "MLA0");
        assert_eq!(response["sample"][1]["item_id"], "MLA100");
        assert_eq!(pages.load(Ordering::Relaxed), 12);
        assert_eq!(batches.load(Ordering::Relaxed), 51);
        Ok(())
    }

    #[test]
    fn csv_keeps_plain_text_and_neutralizes_formulas() {
        assert_eq!(spreadsheet_text("Café, acero"), "Café, acero");
        assert_eq!(spreadsheet_text("  =1+1"), "'  =1+1");
        assert_eq!(spreadsheet_text("\tcolumna"), "'\tcolumna");
    }
}
