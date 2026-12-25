use crate::error::DocsyError;

#[tauri::command]
pub fn get_app_settings() -> Result<crate::services::history::AppSettings, DocsyError> {
    crate::services::history::get_settings().map_err(|e| DocsyError::Unknown {
        message: e.to_string(),
    })
}

#[tauri::command]
pub fn set_app_settings(settings: crate::services::history::AppSettings) -> Result<(), DocsyError> {
    for proxy in &settings.custom_gh_proxies {
        let trimmed = proxy.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed = reqwest::Url::parse(trimmed).map_err(|_| DocsyError::Unknown {
            message: format!("自定义代理地址格式无效: {trimmed}"),
        })?;
        if parsed.scheme() != "https" {
            return Err(DocsyError::Unknown {
                message: format!("自定义代理地址必须使用 HTTPS: {trimmed}"),
            });
        }
        if parsed.host_str().is_none() {
            return Err(DocsyError::Unknown {
                message: format!("自定义代理地址缺少有效主机名: {trimmed}"),
            });
        }
    }
    if let Some(selected) = settings.selected_gh_proxy.as_deref() {
        let trimmed = selected.trim();
        if !trimmed.is_empty()
            && !trimmed.eq_ignore_ascii_case("auto")
            && !trimmed.eq_ignore_ascii_case("direct")
        {
            let parsed = reqwest::Url::parse(trimmed).map_err(|_| DocsyError::Unknown {
                message: format!("所选代理地址格式无效: {trimmed}"),
            })?;
            if parsed.scheme() != "https" || parsed.host_str().is_none() {
                return Err(DocsyError::Unknown {
                    message: format!("所选代理地址必须使用有效的 HTTPS 地址: {trimmed}"),
                });
            }
        }
    }
    if let Some(manifest_url) = settings.tool_manifest_url.as_deref() {
        let trimmed = manifest_url.trim();
        if !trimmed.is_empty() {
            let parsed = reqwest::Url::parse(trimmed).map_err(|_| DocsyError::Unknown {
                message: format!("工具清单地址格式无效: {trimmed}"),
            })?;
            if parsed.scheme() != "https" || parsed.host_str().is_none() {
                return Err(DocsyError::Unknown {
                    message: format!("工具清单地址必须使用有效的 HTTPS 地址: {trimmed}"),
                });
            }
        }
    }

    crate::services::history::save_settings(&settings).map_err(|e| DocsyError::Unknown {
        message: e.to_string(),
    })
}

#[tauri::command]
pub async fn check_external_tool(
    tool_name: String,
) -> Result<crate::external::ToolStatus, DocsyError> {
    tauri::async_runtime::spawn_blocking(move || crate::external::check_by_name(&tool_name))
        .await
        .map_err(|e| DocsyError::Unknown {
            message: e.to_string(),
        })
}

#[tauri::command]
pub async fn install_external_tool(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    tool_name: String,
) -> Result<String, String> {
    super::run_managed(&manager, "install_external_tool", None, move |_token| {
        crate::external::install_by_name(&tool_name)
    })
    .await
}

#[tauri::command]
pub async fn install_external_tool_from_package(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    tool_name: String,
    package_path: String,
) -> Result<String, String> {
    super::run_managed(
        &manager,
        "install_external_tool_from_package",
        None,
        move |_token| {
            let installed =
                crate::external::managed::install_tool_from_package(&tool_name, &package_path)?;
            crate::external::validate_tool(&tool_name)?;
            Ok(installed)
        },
    )
    .await
}

#[tauri::command]
pub fn get_managed_tools_dir() -> String {
    crate::external::managed::tools_root().display().to_string()
}

#[tauri::command]
pub fn open_managed_tools_dir() -> Result<(), DocsyError> {
    crate::external::managed::open_tools_root().map_err(|e| DocsyError::Unknown {
        message: e.to_string(),
    })
}

#[tauri::command]
pub async fn remove_managed_tool(tool_name: String) -> Result<String, DocsyError> {
    tauri::async_runtime::spawn_blocking(move || -> Result<String, DocsyError> {
        crate::external::managed::remove_managed_tool(&tool_name).map_err(|e| {
            DocsyError::Unknown {
                message: e.to_string(),
            }
        })?;
        Ok(format!("已清除 {} 的托管安装", tool_name))
    })
    .await
    .map_err(|e| DocsyError::Unknown {
        message: e.to_string(),
    })?
}

#[tauri::command]
pub async fn open_terminal_to_install(tool_name: String) -> Result<(), DocsyError> {
    tauri::async_runtime::spawn_blocking(move || crate::external::install_via_terminal(&tool_name))
        .await
        .map_err(|e| DocsyError::Unknown {
            message: e.to_string(),
        })?
        .map_err(|e| DocsyError::Unknown {
            message: e.to_string(),
        })
}

#[tauri::command]
pub async fn test_github_proxies() -> Result<Vec<crate::external::managed::GhProxySpeedResult>, DocsyError> {
    tauri::async_runtime::spawn_blocking(crate::external::managed::test_all_github_proxies)
        .await
        .map_err(|e| DocsyError::Unknown {
            message: e.to_string(),
        })
}

#[tauri::command]
pub async fn get_extensions_status() -> Result<Vec<crate::external::extensions::ExtensionStatus>, DocsyError> {
    tauri::async_runtime::spawn_blocking(crate::external::extensions::list_extensions_status)
        .await
        .map_err(|e| DocsyError::Unknown {
            message: e.to_string(),
        })
}

#[tauri::command]
pub async fn install_docsy_extension(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    extension_id: String,
    source: Option<String>,
) -> Result<crate::external::extensions::ExtensionStatus, String> {
    super::run_managed(&manager, "install_docsy_extension", None, move |_token| {
        crate::external::extensions::install_extension(&extension_id, source.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn install_docsy_extension_from_package(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    extension_id: String,
    package_path: String,
) -> Result<crate::external::extensions::ExtensionStatus, String> {
    super::run_managed(
        &manager,
        "install_docsy_extension_from_package",
        None,
        move |_token| {
            crate::external::extensions::install_extension_from_package(&extension_id, &package_path)
        },
    )
    .await
}

#[tauri::command]
pub async fn remove_docsy_extension(extension_id: String) -> Result<String, DocsyError> {
    let id_for_msg = extension_id.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), anyhow::Error> {
        crate::external::extensions::remove_extension(&extension_id)
    })
    .await
    .map_err(|e| DocsyError::Unknown {
        message: e.to_string(),
    })?
    .map_err(|e| DocsyError::Unknown {
        message: e.to_string(),
    })?;
    Ok(format!("已清除 {id_for_msg} 扩展目录"))
}

#[tauri::command]
pub fn open_extensions_dir() -> Result<(), DocsyError> {
    crate::external::extensions::open_extensions_dir().map_err(|e| DocsyError::Unknown {
        message: e.to_string(),
    })
}

