#[tauri::command]
pub async fn analyze_image_paddler_folder(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    folder: String,
    folders: Option<Vec<String>>,
    image_paths: Option<Vec<String>>,
) -> Result<crate::image_paddler::AnalyzeResult, String> {
    super::run_managed(
        &manager,
        "analyze_image_paddler_folder",
        None,
        move |_token| {
            crate::image_paddler::analyze(&crate::image_paddler::AnalyzeArgs {
                folder,
                folders,
                image_paths,
            })
        },
    )
    .await
}

#[tauri::command]
pub async fn run_image_paddler(
    manager: tauri::State<'_, std::sync::Arc<crate::operations::OperationManager>>,
    args: crate::image_paddler::RunArgs,
) -> Result<crate::image_paddler::RunResult, String> {
    super::run_managed(&manager, "run_image_paddler", None, move |_token| {
        crate::image_paddler::run(&args)
    })
    .await
}
