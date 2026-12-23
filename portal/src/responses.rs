use axum::{
    Json,
    http::{StatusCode, header::CACHE_CONTROL},
    response::{Html, IntoResponse, Response},
};
use serde_json::json;

use crate::routing::Gate;

fn with_no_store(mut response: Response) -> Response {
    response.headers_mut().insert(
        CACHE_CONTROL,
        "no-store".parse().expect("static header value"),
    );
    response
}

pub(crate) fn origin_forbidden_response(is_api: bool) -> Response {
    let response = if is_api {
        (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "cross_origin_rejected" })),
        )
            .into_response()
    } else {
        (
            StatusCode::FORBIDDEN,
            Html(error_page("请求被拒绝", "跨站请求未通过同源校验。")),
        )
            .into_response()
    };
    with_no_store(response)
}

pub(crate) fn forbidden_response(gate: Gate, is_api: bool) -> Response {
    let (code, message) = match gate {
        Gate::Login => ("login_disabled", "登录入口已关闭"),
        Gate::Admin => ("admin_disabled", "管理入口已关闭"),
    };
    let response = if is_api {
        (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": code, "message": message })),
        )
            .into_response()
    } else {
        (
            StatusCode::FORBIDDEN,
            Html(error_page("入口已关闭", message)),
        )
            .into_response()
    };
    with_no_store(response)
}

pub(crate) fn upstream_error_response(is_api: bool) -> Response {
    let response = if is_api {
        (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": "upstream_unavailable" })),
        )
            .into_response()
    } else {
        (
            StatusCode::BAD_GATEWAY,
            Html(error_page(
                "服务暂不可用",
                "Core 暂时无法连接，请稍后重试。",
            )),
        )
            .into_response()
    };
    with_no_store(response)
}

fn error_page(title: &str, message: &str) -> String {
    format!(
        r#"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<style>
body {{ margin: 0; min-height: 100vh; display: grid; place-items: center; background: #f8fafc; color: #0f172a; font-family: system-ui, -apple-system, "Segoe UI", sans-serif; }}
main {{ width: min(28rem, calc(100% - 3rem)); padding: 2rem; border: 1px solid #e2e8f0; border-radius: 1rem; background: #fff; box-shadow: 0 12px 40px rgb(15 23 42 / 8%); }}
h1 {{ margin: 0 0 .75rem; font-size: 1.4rem; }}
p {{ margin: 0; color: #475569; line-height: 1.7; }}
</style>
</head>
<body><main><h1>{title}</h1><p>{message}</p></main></body>
</html>"#
    )
}
