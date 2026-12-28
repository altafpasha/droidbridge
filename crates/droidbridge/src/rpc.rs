use std::sync::Arc;

use axum::Router;
use axum::extract::{DefaultBodyLimit, Request as HttpRequest, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use db_mtp_engine::error::ErrorClass;
use db_mtp_engine::{
    ConflictPolicy, EngineError, PasteRequest, TransferDirection, TransferRequest,
};
use serde_json::{Value, json};

use crate::Hub;
use crate::guard::{check_request, constant_time_eq};

const MAX_RPC_BODY_BYTES: usize = 4 << 20;

const ERR_PARSE: i64 = -32700;
const ERR_INVALID_REQUEST: i64 = -32600;
const ERR_METHOD_NOT_FOUND: i64 = -32601;
const ERR_INVALID_PARAMS: i64 = -32602;
const ERR_UNAUTHORIZED: i64 = -32001;
const ERR_DEVICE_NOT_FOUND: i64 = -32010;
const ERR_DEVICE_LOCKED: i64 = -32011;
const ERR_DEVICE_BUSY: i64 = -32012;
const ERR_DEVICE_DISCONNECTED: i64 = -32013;
const ERR_NOT_FOUND: i64 = -32020;
const ERR_ALREADY_EXISTS: i64 = -32021;
const ERR_ACCESS_DENIED: i64 = -32022;
const ERR_STORAGE_FULL: i64 = -32023;
const ERR_TRANSFER_NOT_FOUND: i64 = -32030;
const ERR_MTP: i64 = -32040;

type RpcFail = (i64, String);

const METHODS: &[&str] = &[
    "system.listMethods",
    "db.getVersion",
    "db.getState",
    "db.getOptions",
    "db.setOptions",
    "db.shutdown",
    "db.listDevices",
    "db.getDevice",
    "db.refreshDevices",
    "db.connect",
    "db.disconnect",
    "db.listStorages",
    "db.list",
    "db.stat",
    "db.createDirectory",
    "db.rename",
    "db.delete",
    "db.upload",
    "db.download",
    "db.probeConflicts",
    "db.paste",
    "db.retryTransfer",
    "db.getTransfer",
    "db.listTransfers",
    "db.cancelTransfer",
    "db.clearFinishedTransfers",
];

pub fn router(hub: Arc<Hub>, port: u16) -> Router {
    Router::new()
        .route("/jsonrpc", post(jsonrpc_handler))
        .layer(DefaultBodyLimit::max(MAX_RPC_BODY_BYTES))
        .with_state(hub)
        .layer(middleware::from_fn_with_state(port, guard_middleware))
}

async fn guard_middleware(State(port): State<u16>, req: HttpRequest, next: Next) -> Response {
    if let Err(status) = check_request(&req, port) {
        return status.into_response();
    }
    next.run(req).await
}

async fn jsonrpc_handler(State(hub): State<Arc<Hub>>, body: bytes::Bytes) -> Response {
    match serde_json::from_slice::<Value>(&body) {
        Ok(v) => axum::Json(handle(&hub, v).await).into_response(),
        Err(e) => (
            StatusCode::OK,
            axum::Json(json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": { "code": ERR_PARSE, "message": format!("Parse error: {e}") }
            })),
        )
            .into_response(),
    }
}

pub async fn handle(hub: &Arc<Hub>, body: Value) -> Value {
    match body {
        Value::Array(calls) => {
            if calls.is_empty() {
                return rpc_error(Value::Null, ERR_INVALID_REQUEST, "Empty batch.");
            }
            let mut out = Vec::with_capacity(calls.len());
            for call in calls {
                out.push(handle_one(hub, call).await);
            }
            Value::Array(out)
        }
        call => handle_one(hub, call).await,
    }
}

async fn handle_one(hub: &Arc<Hub>, call: Value) -> Value {
    let Some(obj) = call.as_object() else {
        return rpc_error(
            Value::Null,
            ERR_INVALID_REQUEST,
            "Request must be an object.",
        );
    };
    let id = obj.get("id").cloned().unwrap_or(Value::Null);
    if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return rpc_error(id, ERR_INVALID_REQUEST, "jsonrpc must be '2.0'.");
    }
    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        return rpc_error(id, ERR_INVALID_REQUEST, "Missing method name.");
    };
    let mut params = match obj.get("params") {
        None => Vec::new(),
        Some(Value::Array(arr)) => arr.clone(),
        Some(_) => return rpc_error(id, ERR_INVALID_PARAMS, "params must be an array."),
    };

    let authorized = match params
        .first()
        .and_then(Value::as_str)
        .and_then(|s| s.strip_prefix("token:"))
    {
        Some(tok) if constant_time_eq(tok.as_bytes(), hub.token.as_bytes()) => {
            params.remove(0);
            true
        }
        _ => false,
    };

    if !authorized {
        return rpc_error(id, ERR_UNAUTHORIZED, "Unauthorized.");
    }

    let arg = match params.first() {
        None => json!({}),
        Some(v) if v.is_object() => v.clone(),
        Some(Value::Null) => json!({}),
        Some(_) => {
            return rpc_error(
                id,
                ERR_INVALID_PARAMS,
                "Method parameter must be a JSON object.",
            );
        }
    };

    match dispatch(hub, method, &arg).await {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, message)) => rpc_error(id, code, &message),
    }
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

fn req_str<'a>(arg: &'a Value, key: &str) -> Result<&'a str, RpcFail> {
    arg.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| (ERR_INVALID_PARAMS, format!("Missing or invalid '{key}'.")))
}

fn opt_str<'a>(arg: &'a Value, key: &str) -> Option<&'a str> {
    arg.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn parse_conflict_policy(arg: &Value, default: ConflictPolicy) -> Result<ConflictPolicy, RpcFail> {
    match arg.get("conflict_policy") {
        None | Some(Value::Null) => Ok(default),
        Some(v) => serde_json::from_value(v.clone())
            .map_err(|_| (ERR_INVALID_PARAMS, "Invalid conflict_policy.".to_string())),
    }
}

fn map_engine_error(err: EngineError) -> RpcFail {
    let code = match err.class {
        ErrorClass::InvalidPath => ERR_INVALID_PARAMS,
        ErrorClass::NameTooLong | ErrorClass::AccessDenied | ErrorClass::PermissionDenied => {
            ERR_ACCESS_DENIED
        }
        ErrorClass::DeviceLockedOrNoStorage => ERR_DEVICE_LOCKED,
        ErrorClass::ExclusiveAccess | ErrorClass::Busy => ERR_DEVICE_BUSY,
        ErrorClass::DeviceDisconnected => ERR_DEVICE_DISCONNECTED,
        ErrorClass::AlreadyExists => ERR_ALREADY_EXISTS,
        ErrorClass::StorageFull => ERR_STORAGE_FULL,
        ErrorClass::NotFound => {
            if err.message.starts_with("Device ") {
                ERR_DEVICE_NOT_FOUND
            } else if err.message.starts_with("Transfer ") {
                ERR_TRANSFER_NOT_FOUND
            } else {
                ERR_NOT_FOUND
            }
        }
        ErrorClass::StaleHandle
        | ErrorClass::DeviceReset
        | ErrorClass::Unsupported
        | ErrorClass::Cancelled
        | ErrorClass::Timeout
        | ErrorClass::Io
        | ErrorClass::Protocol => ERR_MTP,
    };
    (code, err.message)
}

async fn dispatch(hub: &Arc<Hub>, method: &str, arg: &Value) -> Result<Value, RpcFail> {
    match method {
        "system.listMethods" => Ok(json!(METHODS)),
        "db.getVersion" => Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "engine_version": db_mtp_engine::engine_version(),
            "platform": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
        })),
        "db.getState" => {
            let devices = hub.manager.list_devices().await;
            let transfers = hub.manager.list_transfers().await;
            let options = hub.options.get();
            let default_download_dir = hub.options.effective_download_dir(&hub.downloads_dir);
            Ok(json!({
                "version": env!("CARGO_PKG_VERSION"),
                "devices": devices,
                "transfers": transfers,
                "options": options,
                "default_download_dir": default_download_dir,
            }))
        }
        "db.getOptions" => Ok(json!(hub.options.get())),
        "db.setOptions" => {
            let updated = hub
                .options
                .update(&hub.data_dir, arg)
                .map_err(|e| (ERR_INVALID_PARAMS, e))?;
            let effective = hub.options.effective_download_dir(&hub.downloads_dir);
            hub.manager.set_default_download_dir(effective).await;
            Ok(json!(updated))
        }
        "db.shutdown" => {
            hub.shutdown_notify.notify_waiters();
            Ok(json!({ "shutting_down": true }))
        }
        "db.listDevices" => Ok(json!(hub.manager.list_devices().await)),
        "db.getDevice" => {
            let device_id = req_str(arg, "device_id")?;
            let dev = hub
                .manager
                .get_device(device_id)
                .await
                .map_err(map_engine_error)?;
            Ok(json!(dev))
        }
        "db.refreshDevices" => {
            let devs = hub
                .manager
                .refresh_devices()
                .await
                .map_err(map_engine_error)?;
            Ok(json!(devs))
        }
        "db.connect" => {
            let device_id = req_str(arg, "device_id")?;
            let details = hub
                .manager
                .connect(device_id)
                .await
                .map_err(map_engine_error)?;
            Ok(json!(details))
        }
        "db.disconnect" => {
            let device_id = req_str(arg, "device_id")?;
            let dev = hub
                .manager
                .disconnect(device_id)
                .await
                .map_err(map_engine_error)?;
            Ok(json!(dev))
        }
        "db.listStorages" => {
            let device_id = req_str(arg, "device_id")?;
            let storages = hub
                .manager
                .list_storages(device_id)
                .await
                .map_err(map_engine_error)?;
            Ok(json!(storages))
        }
        "db.list" => {
            let device_id = req_str(arg, "device_id")?;
            let path = req_str(arg, "path")?;
            let mut entries = hub
                .manager
                .list(device_id, path)
                .await
                .map_err(map_engine_error)?;
            if !hub.options.get().show_hidden_files {
                entries.retain(|e| !e.name.starts_with('.'));
            }
            Ok(json!(entries))
        }
        "db.stat" => {
            let device_id = req_str(arg, "device_id")?;
            let path = req_str(arg, "path")?;
            let entry = hub
                .manager
                .stat(device_id, path)
                .await
                .map_err(map_engine_error)?;
            Ok(json!(entry))
        }
        "db.createDirectory" => {
            let device_id = req_str(arg, "device_id")?;
            let path = req_str(arg, "path")?;
            let entry = hub
                .manager
                .create_directory(device_id, path)
                .await
                .map_err(map_engine_error)?;
            Ok(json!(entry))
        }
        "db.rename" => {
            let device_id = req_str(arg, "device_id")?;
            let path = req_str(arg, "path")?;
            let new_name = req_str(arg, "new_name")?;
            let entry = hub
                .manager
                .rename(device_id, path, new_name)
                .await
                .map_err(map_engine_error)?;
            Ok(json!(entry))
        }
        "db.delete" => {
            let device_id = req_str(arg, "device_id")?;
            let path = req_str(arg, "path")?;
            hub.manager
                .delete(device_id, path)
                .await
                .map_err(map_engine_error)?;
            Ok(json!({ "deleted": true }))
        }
        "db.upload" => {
            let device_id = req_str(arg, "device_id")?;
            let local_path = req_str(arg, "local_path")?;
            let remote_path = req_str(arg, "remote_path")?;
            let policy = parse_conflict_policy(arg, hub.options.get().conflict_policy)?;
            let cut = arg.get("cut").and_then(Value::as_bool).unwrap_or(false);
            let tx = hub
                .manager
                .start_transfer(TransferRequest {
                    device_id: device_id.to_string(),
                    direction: TransferDirection::Upload,
                    local_path: local_path.to_string(),
                    remote_path: remote_path.to_string(),
                    conflict_policy: policy,
                    cut,
                    ..Default::default()
                })
                .await
                .map_err(map_engine_error)?;
            Ok(json!(tx))
        }
        "db.download" => {
            let device_id = req_str(arg, "device_id")?;
            let remote_path = req_str(arg, "remote_path")?;
            let vpath = db_mtp_engine::VirtualPath::parse(remote_path).map_err(map_engine_error)?;
            let remote_name = vpath.file_name().ok_or((
                ERR_INVALID_PARAMS,
                "remote_path must name a file.".to_string(),
            ))?;
            let default_dir = hub.options.effective_download_dir(&hub.downloads_dir);
            let local_path = hub
                .manager
                .resolve_download_target(&default_dir, opt_str(arg, "local_path"), remote_name)
                .map_err(map_engine_error)?;
            let policy = parse_conflict_policy(arg, hub.options.get().conflict_policy)?;
            let cut = arg.get("cut").and_then(Value::as_bool).unwrap_or(false);
            let tx = hub
                .manager
                .start_transfer(TransferRequest {
                    device_id: device_id.to_string(),
                    direction: TransferDirection::Download,
                    local_path,
                    remote_path: remote_path.to_string(),
                    conflict_policy: policy,
                    cut,
                    ..Default::default()
                })
                .await
                .map_err(map_engine_error)?;
            Ok(json!(tx))
        }
        "db.probeConflicts" => {
            let req: PasteRequest = serde_json::from_value(arg.clone()).map_err(|e| {
                (
                    ERR_INVALID_PARAMS,
                    format!("Invalid paste probe payload: {e}"),
                )
            })?;
            let conflicts = hub
                .manager
                .probe_conflicts(&req)
                .await
                .map_err(map_engine_error)?;
            Ok(json!(conflicts))
        }
        "db.paste" => {
            let req: PasteRequest = serde_json::from_value(arg.clone())
                .map_err(|e| (ERR_INVALID_PARAMS, format!("Invalid paste payload: {e}")))?;
            let res = hub.manager.paste(req).await.map_err(map_engine_error)?;
            Ok(json!(res))
        }
        "db.retryTransfer" => {
            let id = req_str(arg, "transfer_id")?;
            let tx = hub
                .manager
                .retry_transfer(id)
                .await
                .map_err(map_engine_error)?;
            Ok(json!(tx))
        }
        "db.getTransfer" => {
            let id = req_str(arg, "transfer_id")?;
            let tx = hub
                .manager
                .get_transfer(id)
                .await
                .map_err(map_engine_error)?;
            Ok(json!(tx))
        }
        "db.listTransfers" => Ok(json!(hub.manager.list_transfers().await)),
        "db.cancelTransfer" => {
            let id = req_str(arg, "transfer_id")?;
            let tx = hub
                .manager
                .cancel_transfer(id)
                .await
                .map_err(map_engine_error)?;
            Ok(json!(tx))
        }
        "db.clearFinishedTransfers" => {
            let removed = hub.manager.clear_finished_transfers().await;
            Ok(json!({ "removed": removed }))
        }
        _ => Err((
            ERR_METHOD_NOT_FOUND,
            format!("Method '{method}' not found."),
        )),
    }
}
