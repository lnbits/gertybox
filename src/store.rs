use crate::lnbits::extension::host;
use crate::{Device, Error, Outcome};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Row {
    settings_json: String,
}

pub fn list() -> Outcome<Vec<Device>> {
    let result = host::storage_get_paginated(&host::PageRequest {
        table: "devices".into(),
        filters_json: "{}".into(),
        search: String::new(),
        search_fields: Vec::new(),
        sort_by: "id".into(),
        descending: false,
        limit: 100,
        offset: 0,
    });
    let rows: Vec<Row> = serde_json::from_str(&result.rows_json)?;
    rows.into_iter().map(decode).collect()
}

pub fn get(id: &str) -> Outcome<Device> {
    let row = host::storage_get(&request(id))
        .data_json
        .ok_or(Error(404, "Device unavailable."))?;
    decode(serde_json::from_str(&row)?)
}

pub fn save(device: &Device) -> Outcome<()> {
    let row = json!({"id":device.id, "settings_json":serde_json::to_string(device)?});
    host::storage_set(&host::WriteRequest {
        table: "devices".into(),
        data_json: row.to_string(),
    });
    Ok(())
}

pub fn delete(id: &str) {
    host::storage_delete(&request(id));
}

fn request(id: &str) -> host::ReadRequest {
    host::ReadRequest {
        table: "devices".into(),
        id: id.to_owned(),
    }
}

fn decode(row: Row) -> Outcome<Device> {
    Ok(serde_json::from_str(&row.settings_json)?)
}
