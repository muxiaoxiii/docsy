use anyhow::Result;

pub fn has_drawtext() -> Result<bool> {
    Ok(crate::external::FfmpegTool
        .binary_path_with_drawtext()
        .is_ok())
}
