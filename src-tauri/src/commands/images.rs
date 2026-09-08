use crate::storage::request_store::{ImageRecord, RequestStore};
use tauri::State;

#[tauri::command]
pub fn list_image_records(
    request_store: State<'_, RequestStore>,
) -> Result<Vec<ImageRecord>, String> {
    request_store
        .list_image_records()
        .map_err(|error| format!("无法读取图片记录: {error}"))
}

#[tauri::command]
pub fn get_image_record(
    image_id: String,
    request_store: State<'_, RequestStore>,
) -> Result<Option<ImageRecord>, String> {
    request_store
        .image_record(&image_id)
        .map_err(|error| format!("无法读取图片记录: {error}"))
}

#[tauri::command]
pub fn delete_image_record(
    image_id: String,
    request_store: State<'_, RequestStore>,
) -> Result<bool, String> {
    let record = request_store
        .image_record(&image_id)
        .map_err(|error| format!("无法读取图片记录: {error}"))?;
    let deleted = request_store
        .delete_image_record(&image_id)
        .map_err(|error| format!("无法删除图片记录: {error}"))?;
    if deleted {
        if let Some(record) = record {
            let _ = std::fs::remove_file(record.file_path);
        }
    }
    Ok(deleted)
}
