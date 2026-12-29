//! The AgentLens desktop application: a thin shell over `agentlens-core`.

pub mod api;

use std::sync::Arc;

use api::{Answer, Context, Filters};
use serde::Serialize;
use tauri::State;

type Shared<'a> = State<'a, Arc<Context>>;

/// Runs a blocking analysis off the UI thread.
async fn blocking<T, F>(ctx: &Shared<'_>, f: F) -> Result<Answer<T>, String>
where
    T: Serialize + Send + 'static,
    F: FnOnce(&Context) -> Result<Answer<T>, String> + Send + 'static,
{
    let ctx = Arc::clone(ctx);
    tauri::async_runtime::spawn_blocking(move || f(&ctx))
        .await
        .map_err(|e| format!("the analysis stopped unexpectedly: {e}"))?
}

#[tauri::command]
async fn refresh(ctx: Shared<'_>) -> Result<Answer<()>, String> {
    blocking(&ctx, api::refresh).await
}

#[tauri::command]
async fn overview(
    ctx: Shared<'_>,
    filters: Filters,
) -> Result<Answer<Vec<api::SourceOverview>>, String> {
    blocking(&ctx, move |c| api::overview(c, &filters)).await
}

#[tauri::command]
async fn advice(
    ctx: Shared<'_>,
    filters: Filters,
) -> Result<Answer<agentlens_core::analyzers::advice::AdviceReport>, String> {
    blocking(&ctx, move |c| api::advice(c, &filters)).await
}

/// The top changes to make, ready to apply (`limit` defaults to 5).
#[tauri::command]
async fn tips(
    ctx: Shared<'_>,
    filters: Filters,
    limit: Option<usize>,
) -> Result<Answer<agentlens_core::analyzers::tips::TipsReport>, String> {
    blocking(&ctx, move |c| api::tips(c, &filters, limit.unwrap_or(5))).await
}

#[tauri::command]
async fn skills(ctx: Shared<'_>, filters: Filters) -> Result<Answer<api::SkillsData>, String> {
    blocking(&ctx, move |c| api::skills(c, &filters)).await
}

/// The period against the window of the same length right before it (never a chosen window).
#[tauri::command]
async fn trend(
    ctx: Shared<'_>,
    filters: Filters,
) -> Result<Answer<agentlens_core::analyzers::trend::TrendReport>, String> {
    blocking(&ctx, move |c| api::trend(c, &filters, None)).await
}

#[tauri::command]
async fn context(
    ctx: Shared<'_>,
    filters: Filters,
) -> Result<Answer<agentlens_core::analyzers::context::ContextReport>, String> {
    blocking(&ctx, move |c| api::context(c, &filters)).await
}

#[tauri::command]
async fn unused(
    ctx: Shared<'_>,
    filters: Filters,
) -> Result<Answer<agentlens_core::analyzers::unused::UnusedReport>, String> {
    blocking(&ctx, move |c| api::unused(c, &filters)).await
}

#[tauri::command]
async fn flow(ctx: Shared<'_>, filters: Filters) -> Result<Answer<api::FlowData>, String> {
    blocking(&ctx, move |c| api::flow(c, &filters)).await
}

#[tauri::command]
async fn cost(
    ctx: Shared<'_>,
    filters: Filters,
    by: String,
    what_if: Option<String>,
    without: Option<Vec<String>>,
) -> Result<Answer<api::CostData>, String> {
    blocking(&ctx, move |c| {
        api::cost(
            c,
            &filters,
            &by,
            what_if.as_deref(),
            &without.unwrap_or_default(),
        )
    })
    .await
}

/// The use of each budget of `budgets.json` in its current window. A budget defines its own window and
/// selection, so of the filters only the time zone counts.
#[tauri::command]
async fn budget(
    ctx: Shared<'_>,
    filters: Filters,
) -> Result<Answer<agentlens_core::analyzers::budget::BudgetReport>, String> {
    blocking(&ctx, move |c| api::budget(c, filters.tz.as_deref())).await
}

/// Peak memory and CPU time grouped by `by`, and the commands with the highest use.
#[tauri::command]
async fn resources(
    ctx: Shared<'_>,
    filters: Filters,
    by: String,
) -> Result<Answer<agentlens_core::analyzers::resources::ResourceReport>, String> {
    blocking(&ctx, move |c| {
        api::resources(
            c,
            &filters,
            &by,
            agentlens_core::analyzers::resources::DEFAULT_TOP,
        )
    })
    .await
}

#[tauri::command]
async fn efficiency(
    ctx: Shared<'_>,
    filters: Filters,
    by: String,
) -> Result<Answer<agentlens_core::analyzers::efficiency::EfficiencyReport>, String> {
    blocking(&ctx, move |c| api::efficiency(c, &filters, &by)).await
}

#[tauri::command]
async fn compare(
    ctx: Shared<'_>,
    filters: Filters,
) -> Result<Answer<agentlens_core::analyzers::compare::CompareReport>, String> {
    blocking(&ctx, move |c| api::compare(c, &filters)).await
}

#[tauri::command]
async fn sessions(
    ctx: Shared<'_>,
    filters: Filters,
) -> Result<Answer<Vec<agentlens_core::analyzers::timeline::SessionSummary>>, String> {
    blocking(&ctx, move |c| api::sessions(c, &filters)).await
}

#[tauri::command]
async fn timeline(
    ctx: Shared<'_>,
    filters: Filters,
    source: String,
    id: String,
) -> Result<Answer<agentlens_core::analyzers::timeline::Timeline>, String> {
    blocking(&ctx, move |c| api::timeline(c, &filters, &source, &id)).await
}

/// The sessions with activity in the last `minutes` minutes. The files are read at the call; of the
/// filters only the sources and the project apply.
#[tauri::command]
async fn live(
    ctx: Shared<'_>,
    filters: Filters,
    minutes: u32,
) -> Result<Answer<agentlens_core::analyzers::live::LiveReport>, String> {
    blocking(&ctx, move |c| api::live(c, &filters, minutes)).await
}

/// The call tree of one session.
#[tauri::command]
async fn call_tree(
    ctx: Shared<'_>,
    filters: Filters,
    source: String,
    id: String,
) -> Result<Answer<agentlens_core::analyzers::calls::CallTree>, String> {
    blocking(&ctx, move |c| api::call_tree(c, &filters, &source, &id)).await
}

/// Exports a view to the file the user chose in the save dialog. Nothing is written without a path,
/// and only that one file.
#[tauri::command]
async fn export_view(
    ctx: Shared<'_>,
    view: String,
    format: String,
    filters: Filters,
    options: Option<api::ExportOptions>,
    path: String,
) -> Result<api::Exported, String> {
    let options = options.unwrap_or_default();
    let ctx = Arc::clone(&ctx);
    tauri::async_runtime::spawn_blocking(move || {
        api::export_to(&ctx, &view, &format, &filters, &options, path)
    })
    .await
    .map_err(|e| format!("the export stopped unexpectedly: {e}"))?
}

/// The suggested file name for the save dialog.
#[tauri::command]
fn export_name(view: String, format: String, tz: Option<String>) -> String {
    api::export_file_name(&view, &format, tz.as_deref())
}

/// The time zones the `tz` filter accepts, for the time zone setting.
#[tauri::command]
fn time_zones() -> Vec<String> {
    api::time_zones()
}

/// The directory that holds the running application's binaries (the CLI and the MCP server sit next to it).
fn bin_dir() -> Result<std::path::PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot find the application: {e}"))?;
    exe.parent()
        .map(std::path::Path::to_path_buf)
        .ok_or_else(|| "cannot find the folder of the application".to_string())
}

/// The state of the command line tool links (on Windows: the user `PATH` entry); writes nothing.
#[tauri::command]
async fn cli_tools_status(ctx: Shared<'_>) -> Result<Answer<api::CliTools>, String> {
    let dir = bin_dir()?;
    blocking(&ctx, move |c| api::cli_tools_status(c, &dir)).await
}

/// Links (or copies) the CLI and the MCP server into `~/.local/bin`; on Windows adds their folder to the
/// user `PATH`.
#[tauri::command]
async fn cli_tools_install(ctx: Shared<'_>) -> Result<Answer<api::CliTools>, String> {
    let dir = bin_dir()?;
    blocking(&ctx, move |c| api::install_cli_tools(c, &dir)).await
}

/// Removes the links (or copies, or the user `PATH` entry on Windows) that `cli_tools_install` made.
#[tauri::command]
async fn cli_tools_remove(ctx: Shared<'_>) -> Result<Answer<api::CliTools>, String> {
    let dir = bin_dir()?;
    blocking(&ctx, move |c| api::remove_cli_tools(c, &dir)).await
}

/// Starts the application.
pub fn run() {
    let shared = Context::system().expect("cannot determine the home directory");
    tauri::Builder::default()
        // Checks for and installs updates when the user asks (the only network call of the application).
        // It sets tauri-plugin-updater up itself; registering that one here too is an error.
        .plugin(tauri_plugin_helix::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(Arc::new(shared))
        .invoke_handler(tauri::generate_handler![
            export_view,
            export_name,
            time_zones,
            refresh,
            overview,
            skills,
            advice,
            tips,
            context,
            unused,
            flow,
            cost,
            budget,
            efficiency,
            resources,
            trend,
            compare,
            sessions,
            timeline,
            live,
            call_tree,
            cli_tools_status,
            cli_tools_install,
            cli_tools_remove
        ])
        .run(tauri::generate_context!())
        .expect("error while running AgentLens");
}
