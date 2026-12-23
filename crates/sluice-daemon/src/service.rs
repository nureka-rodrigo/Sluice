//! `sluiced` as a Windows service: register it, start and stop it, ask for
//! its state. The service manager (SCM) runs the daemon itself from the
//! command line registered here (see `run_as_service`).
//!
//! The commands that change the service need administrator rights; `status`
//! only asks the SCM for query rights, so any user can run it.

use std::ffi::OsString;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use sluice_capture_win::process::normalise_path;
use sluice_core::{AppId, Limiter, Lockdown};
use sluice_ipc::{client, Request};
use sluice_limit_win::WindowsLimiter;
use windows_service::define_windows_service;
use windows_service::service::{
    Service, ServiceAccess, ServiceAction, ServiceActionType, ServiceControl, ServiceControlAccept,
    ServiceErrorControl, ServiceExitCode, ServiceFailureActions, ServiceFailureResetPeriod,
    ServiceInfo, ServiceStartType, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{
    self, ServiceControlHandlerResult, ServiceStatusHandle,
};
use windows_service::service_dispatcher;
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};

use crate::cli::{Command, LimitCommand, EXIT_FAILED, EXIT_NEEDS_ADMIN, EXIT_OK, EXIT_USAGE};
use crate::installpath::SetupPlan;
use crate::limits::{firewall_group, group_to_clear};
use crate::logfile::{RotatingFile, LOG_CAP};
use crate::{datadir, installpath, server};

/// The name the service is registered under.
pub const SERVICE_NAME: &str = "Sluice";

/// Gives tests a service name of their own. Only administrators can register
/// services, so honouring it adds no new risk.
const NAME_ENV: &str = "SLUICE_SERVICE_NAME";

const DISPLAY_NAME: &str = "Sluice network monitor";
const DESCRIPTION: &str = "Measures network use per app for the Sluice app. \
                           Reads traffic only; nothing leaves this PC.";

/// `ERROR_SERVICE_ALREADY_RUNNING`.
const ALREADY_RUNNING: i32 = 1056;
/// `ERROR_SERVICE_DOES_NOT_EXIST`.
const DOES_NOT_EXIST: i32 = 1060;
/// `ERROR_SERVICE_NOT_ACTIVE`.
const NOT_ACTIVE: i32 = 1062;
/// `ERROR_SERVICE_MARKED_FOR_DELETE`.
const MARKED_FOR_DELETE: i32 = 1072;

/// How long `start` waits for Running, and `stop` for Stopped.
const START_LIMIT: Duration = Duration::from_secs(30);
const STOP_LIMIT: Duration = Duration::from_secs(15);
const POLL: Duration = Duration::from_millis(200);

/// The registered name: `SLUICE_SERVICE_NAME`, else [`SERVICE_NAME`].
pub fn service_name() -> String {
    std::env::var(NAME_ENV)
        .ok()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| SERVICE_NAME.to_string())
}

/// Where the service is, as far as a user cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    NotInstalled,
    Stopped,
    StartPending,
    Running,
    StopPending,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::NotInstalled => "not_installed",
            State::Stopped => "stopped",
            State::StartPending => "start_pending",
            State::Running => "running",
            State::StopPending => "stop_pending",
        }
    }

    /// Starting or stopping: the service refuses control requests now.
    pub fn is_pending(self) -> bool {
        matches!(self, State::StartPending | State::StopPending)
    }

    /// Paused states do not occur (the service accepts neither), but a
    /// paused service is alive, so it counts as running.
    pub fn from_raw(state: ServiceState) -> Self {
        match state {
            ServiceState::Stopped => State::Stopped,
            ServiceState::StartPending | ServiceState::ContinuePending => State::StartPending,
            ServiceState::StopPending => State::StopPending,
            ServiceState::Running | ServiceState::Paused | ServiceState::PausePending => {
                State::Running
            }
        }
    }
}

fn code(e: &windows_service::Error) -> Option<i32> {
    match e {
        windows_service::Error::Winapi(io) => io.raw_os_error(),
        _ => None,
    }
}

fn manager(access: ServiceManagerAccess) -> Result<ServiceManager> {
    ServiceManager::local_computer(None::<&str>, access)
        .context("could not reach the Windows service manager")
}

/// The service, or `None` if it is not installed.
fn open(name: &str, access: ServiceAccess) -> Result<Option<Service>> {
    let manager = manager(ServiceManagerAccess::CONNECT)?;
    match manager.open_service(name, access) {
        Ok(service) => Ok(Some(service)),
        Err(e) if code(&e) == Some(DOES_NOT_EXIST) => Ok(None),
        Err(e) => Err(e).with_context(|| format!("could not open the {name} service")),
    }
}

fn state_of(service: &Service) -> Result<State> {
    let status = service
        .query_status()
        .context("could not read the service state")?;
    Ok(State::from_raw(status.current_state))
}

/// The state once any start or stop in progress has finished. A pending
/// service rejects stop requests, so callers wait it out first.
fn settle(service: &Service) -> Result<State> {
    let began = Instant::now();
    loop {
        let state = state_of(service)?;
        if !state.is_pending() {
            return Ok(state);
        }
        if began.elapsed() > START_LIMIT {
            bail!(
                "the service is still {} after {} s",
                state.as_str(),
                START_LIMIT.as_secs()
            );
        }
        std::thread::sleep(POLL);
    }
}

/// Poll until `done` is true for the state, or `limit` passes. `fail` can
/// end the wait early with a message.
fn wait(
    service: &Service,
    limit: Duration,
    what: &str,
    done: impl Fn(State) -> bool,
    fail: impl Fn(State) -> Option<String>,
) -> Result<()> {
    let began = Instant::now();
    loop {
        let state = state_of(service)?;
        if done(state) {
            return Ok(());
        }
        if let Some(message) = fail(state) {
            bail!(message);
        }
        if began.elapsed() > limit {
            bail!("the service did not {what} within {} s", limit.as_secs());
        }
        std::thread::sleep(POLL);
    }
}

pub fn status(name: &str) -> Result<State> {
    match open(name, ServiceAccess::QUERY_STATUS)? {
        Some(service) => state_of(&service),
        None => Ok(State::NotInstalled),
    }
}

/// What `install` needs on the service handle. Restart actions in the
/// failure policy need SERVICE_START too, or ChangeServiceConfig2 fails with
/// access denied.
fn install_access() -> ServiceAccess {
    ServiceAccess::CHANGE_CONFIG | ServiceAccess::START
}

fn service_info(name: &str, exe: &Path) -> ServiceInfo {
    ServiceInfo {
        name: name.into(),
        display_name: DISPLAY_NAME.into(),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        // The crate quotes the path and the arguments.
        executable_path: exe.to_path_buf(),
        launch_arguments: vec!["service".into()],
        dependencies: vec![],
        // LocalSystem: ETW and the pipe owner check assume it. Named rather
        // than `None`, which would leave an existing service's account alone,
        // so Repair puts it back.
        account_name: Some("LocalSystem".into()),
        account_password: None,
    }
}

/// Register the service, or bring an existing registration up to date
/// (Repair). Leaves its state alone.
pub fn install(name: &str, exe: &Path, allow_any_path: bool) -> Result<()> {
    if !allow_any_path && !installpath::is_safe_location(exe, &installpath::install_roots()) {
        bail!(
            "{} is in a folder that ordinary users can write to, and the service runs as \
             SYSTEM. Put sluiced.exe under Program Files (the Sluice installer does this) \
             and install from there.",
            exe.display()
        );
    }
    let info = service_info(name, exe);
    let manager = manager(ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE)?;
    let service = match manager.open_service(name, install_access()) {
        Ok(service) => {
            service
                .change_config(&info)
                .context("could not update the service")?;
            service
        }
        Err(e) if code(&e) == Some(DOES_NOT_EXIST) => manager
            .create_service(&info, install_access())
            .context("could not create the service")?,
        Err(e) => return Err(e).context("could not open the service"),
    };
    service
        .set_description(DESCRIPTION)
        .context("could not set the service description")?;
    // A crash is not left as a dead service: restart after 5 s, 30 s, then
    // 60 s (and every 60 s after that). The count resets after a day.
    let restart = |secs| ServiceAction {
        action_type: ServiceActionType::Restart,
        delay: Duration::from_secs(secs),
    };
    service
        .update_failure_actions(ServiceFailureActions {
            reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(24 * 60 * 60)),
            reboot_msg: None,
            command: None,
            actions: Some(vec![restart(5), restart(30), restart(60)]),
        })
        .context("could not set the restart policy")?;
    // A start that fails (pipe taken, capture refused) exits with an error
    // code instead of crashing; it should be retried too.
    service
        .set_failure_actions_on_non_crash_failures(true)
        .context("could not set the restart policy")?;
    Ok(())
}

/// Stop the service if it runs, then remove it. Fine if it is not installed.
pub fn uninstall(name: &str) -> Result<()> {
    let access = ServiceAccess::DELETE | ServiceAccess::QUERY_STATUS | ServiceAccess::STOP;
    let Some(service) = open(name, access)? else {
        return Ok(());
    };
    stop_service(&service)?;
    match service.delete() {
        Err(e) if code(&e) == Some(MARKED_FOR_DELETE) => Ok(()),
        other => other.context("could not remove the service"),
    }
}

fn not_installed(name: &str) -> anyhow::Error {
    anyhow!("the {name} service is not installed (run `sluiced install` first)")
}

pub fn start(name: &str) -> Result<()> {
    let access = ServiceAccess::START | ServiceAccess::QUERY_STATUS;
    let service = open(name, access)?.ok_or_else(|| not_installed(name))?;
    // Already starting or stopping: let that finish, then decide.
    if settle(&service)? == State::Running {
        return Ok(());
    }
    match service.start::<&str>(&[]) {
        Err(e) if code(&e) == Some(ALREADY_RUNNING) => {}
        other => other.context("could not start the service")?,
    }
    wait_running(&service)
}

fn wait_running(service: &Service) -> Result<()> {
    wait(
        service,
        START_LIMIT,
        "start",
        |s| s == State::Running,
        |s| {
            (s == State::Stopped).then(|| {
                format!(
                    "the service stopped right after starting; see {}",
                    datadir::log_path().display()
                )
            })
        },
    )
}

pub fn stop(name: &str) -> Result<()> {
    let access = ServiceAccess::STOP | ServiceAccess::QUERY_STATUS;
    let service = open(name, access)?.ok_or_else(|| not_installed(name))?;
    stop_service(&service)
}

/// Ask the service to stop and wait until it has. Fine if it is stopped.
fn stop_service(service: &Service) -> Result<()> {
    if settle(service)? == State::Stopped {
        return Ok(());
    }
    match service.stop() {
        Err(e) if code(&e) == Some(NOT_ACTIVE) => return Ok(()),
        other => {
            other.context("could not stop the service")?;
        }
    }
    wait(
        service,
        STOP_LIMIT,
        "stop",
        |s| s == State::Stopped,
        |_| None,
    )
}

/// How long the SCM waits for a start or stop to finish before it counts the
/// service as hung.
const WAIT_HINT: Duration = Duration::from_secs(10);

define_windows_service!(ffi_service_main, service_main);

/// Hand the process to the service manager. Blocks until the service has
/// stopped. Fails at once when run from a console: only the SCM can run
/// this mode.
pub fn run_as_service() -> u8 {
    match service_dispatcher::start(service_name(), ffi_service_main) {
        Ok(()) => EXIT_OK,
        Err(e) => {
            eprintln!(
                "sluiced: could not start as a service ({e}). Only the Windows service manager \
                 runs this mode: use `sluiced install` and `sluiced start`, or run `sluiced` \
                 with no arguments for a console."
            );
            EXIT_FAILED
        }
    }
}

/// The service's own thread, started by the dispatcher.
fn service_main(_arguments: Vec<OsString>) {
    init_file_logging();
    crate::log_start();
    run_service();
}

/// A service has no console, so log to the data folder. If the standard
/// folder cannot be locked down, log nowhere rather than into a folder others
/// may control (the daemon rotates and deletes log files as SYSTEM).
fn init_file_logging() {
    let dir = datadir::data_dir();
    let writer: Box<dyn std::io::Write + Send> =
        if datadir::prepare(&dir, datadir::is_default()).is_ok() {
            Box::new(RotatingFile::open(datadir::log_path(), LOG_CAP))
        } else {
            Box::new(std::io::sink())
        };
    let _ = tracing_subscriber::fmt()
        .with_env_filter(crate::env_filter())
        .with_ansi(false)
        .with_writer(Mutex::new(writer))
        .try_init();
}

fn report(
    handle: &ServiceStatusHandle,
    state: ServiceState,
    accepts: ServiceControlAccept,
    exit_code: ServiceExitCode,
    checkpoint: u32,
) {
    let pending = matches!(
        state,
        ServiceState::StartPending | ServiceState::StopPending
    );
    let status = ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: state,
        controls_accepted: accepts,
        exit_code,
        checkpoint,
        wait_hint: if pending { WAIT_HINT } else { Duration::ZERO },
        process_id: None,
    };
    if let Err(e) = handle.set_service_status(status) {
        tracing::warn!(error = %e, "could not report the service state");
    }
}

/// StartPending, then Running once the pipe is bound and capture is up,
/// then StopPending, then Stopped. A stop request or system shutdown leaves
/// through the same path as Ctrl+C, so the minute in progress is saved.
fn run_service() {
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let mut stop_tx = Some(stop_tx);
    let handle =
        match service_control_handler::register(service_name(), move |control| match control {
            ServiceControl::Stop | ServiceControl::Shutdown => {
                if let Some(tx) = stop_tx.take() {
                    let _ = tx.send(());
                }
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            _ => ServiceControlHandlerResult::NotImplemented,
        }) {
            Ok(handle) => handle,
            Err(e) => {
                tracing::error!(error = %e, "could not register with the service manager");
                return;
            }
        };

    let none = ServiceControlAccept::empty();
    report(
        &handle,
        ServiceState::StartPending,
        none,
        ServiceExitCode::NO_ERROR,
        1,
    );

    let result = match server::runtime() {
        Ok(runtime) => {
            let shutdown = async move {
                // A dropped sender means the same: stop.
                let _ = stop_rx.await;
                report(
                    &handle,
                    ServiceState::StopPending,
                    none,
                    ServiceExitCode::NO_ERROR,
                    1,
                );
                Ok(())
            };
            let ready = move || {
                let accepts = ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN;
                report(
                    &handle,
                    ServiceState::Running,
                    accepts,
                    ServiceExitCode::NO_ERROR,
                    0,
                );
            };
            let result = runtime.block_on(crate::serve(shutdown, ready));
            runtime.shutdown_timeout(crate::SHUTDOWN_TIMEOUT);
            result
        }
        Err(e) => Err(anyhow::Error::new(e).context("could not start the async runtime")),
    };
    let exit_code = match result {
        Ok(()) => ServiceExitCode::NO_ERROR,
        Err(e) => {
            tracing::error!(error = format!("{e:#}"), "sluiced stopped with an error");
            ServiceExitCode::ServiceSpecific(1)
        }
    };
    report(&handle, ServiceState::Stopped, none, exit_code, 0);
}

/// The command line the SCM will run, for tests.
#[cfg(test)]
fn registered_command_line(name: &str) -> Result<String> {
    let service = open(name, ServiceAccess::QUERY_CONFIG)?.ok_or_else(|| not_installed(name))?;
    let config = service
        .query_config()
        .context("could not read the service configuration")?;
    Ok(config.executable_path.to_string_lossy().into_owned())
}

/// Run one of the management commands and return its exit code.
pub fn run(command: Command) -> u8 {
    if !matches!(command, Command::Status { .. }) {
        match sluice_ipc::transport::is_elevated() {
            Ok(true) => {}
            Ok(false) => {
                eprintln!("sluiced: Run this from an administrator terminal.");
                return EXIT_NEEDS_ADMIN;
            }
            Err(e) => {
                eprintln!("sluiced: could not check for administrator rights: {e}");
                return EXIT_FAILED;
            }
        }
    }
    let name = service_name();
    let result = match command {
        Command::Install { allow_any_path } => install_command(&name, allow_any_path),
        Command::Uninstall { purge_data } => uninstall_command(&name, purge_data),
        Command::Start => start(&name).map(|()| println!("The {name} service is running.")),
        Command::Stop => stop(&name).map(|()| println!("The {name} service is stopped.")),
        Command::Status { json } => status(&name).map(|state| {
            if json {
                println!(r#"{{"state":"{}"}}"#, state.as_str());
            } else {
                println!("{}", state.as_str());
            }
        }),
        Command::Setup {
            allow_any_path,
            dir,
        } => setup_command(&name, allow_any_path, dir.as_deref()),
        Command::Limit(limit) => limit_command(limit),
        Command::Console | Command::Service => return EXIT_USAGE,
    };
    match result {
        Ok(()) => EXIT_OK,
        Err(e) => {
            eprintln!("sluiced: {e:#}");
            EXIT_FAILED
        }
    }
}

/// The request for a `sluiced limit` command. The path is spelled the way
/// capture names apps, so the block meets the app the user sees.
fn limit_request(limit: LimitCommand) -> Request {
    match limit {
        LimitCommand::Block(path) => Request::SetBlocked {
            app: AppId(normalise_path(&path)),
            blocked: true,
        },
        LimitCommand::Unblock(path) => Request::SetBlocked {
            app: AppId(normalise_path(&path)),
            blocked: false,
        },
        LimitCommand::Cap(path, rate) => Request::SetCap {
            app: AppId(normalise_path(&path)),
            up_bps: Some(rate),
        },
        LimitCommand::Uncap(path) => Request::SetCap {
            app: AppId(normalise_path(&path)),
            up_bps: None,
        },
        LimitCommand::Schedule(path, schedule) => Request::SetSchedule {
            app: AppId(normalise_path(&path)),
            schedule,
        },
        LimitCommand::Quota(path, quota) => Request::SetQuota {
            app: AppId(normalise_path(&path)),
            quota,
        },
        LimitCommand::Set(path, limit) => Request::SetLimit {
            app: AppId(normalise_path(&path)),
            limit,
        },
        LimitCommand::Lockdown(on) => Request::SetLockdown { on },
        LimitCommand::SaveProfile(name) => Request::SaveProfile { name },
        LimitCommand::ApplyProfile(name) => Request::ApplyProfile { name },
        LimitCommand::DeleteProfile(name) => Request::DeleteProfile { name },
        LimitCommand::BindProfile(name, here) => Request::BindProfile { name, here },
        LimitCommand::BlockNew(on) => Request::SetBlockNew { on },
        LimitCommand::Prompt(on) => Request::SetLimitPrompt { on },
    }
}

/// Ask the running service to change a limit. It checks the caller itself.
fn limit_command(limit: LimitCommand) -> Result<()> {
    let lifts = limit == LimitCommand::Lockdown(false);
    match ask_service(limit) {
        // Restoring the network must not depend on a service that is stopped
        // or cannot read its list.
        Err(e) if lifts => {
            eprintln!("sluiced: warning: {e:#}");
            lift_lockdown(firewall_group(datadir::is_default()))?;
            println!("The network is restored.");
            Ok(())
        }
        other => other,
    }
}

/// Lift a lockdown without the service. Removing the rules needs an
/// administrator, like any change to the firewall.
fn lift_lockdown(group: &str) -> Result<()> {
    // The choice first, so a service that is starting does not cut again.
    let db = datadir::data_dir().join("history.db");
    if db.is_file() {
        if let Err(e) = sluice_store::Store::open(&db).and_then(|s| s.set_lockdown(false)) {
            eprintln!("sluiced: warning: could not clear the lockdown setting: {e}");
        }
    }
    WindowsLimiter::with_group(group)
        .set_lockdown(false)
        .context("could not remove the lockdown rules from Windows Firewall")
}

fn ask_service(limit: LimitCommand) -> Result<()> {
    let request = limit_request(limit);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("could not start the runtime")?;
    runtime
        .block_on(client::change_limits(&request))
        .map_err(Into::into)
}

fn install_command(name: &str, allow_any_path: bool) -> Result<()> {
    let exe = std::env::current_exe().context("could not find sluiced's own path")?;
    install_from(name, &exe, allow_any_path)?;
    println!("The {name} service is installed. Start it with `sluiced start`.");
    Ok(())
}

/// Register `exe` as the service and lock the data folder.
fn install_from(name: &str, exe: &Path, allow_any_path: bool) -> Result<()> {
    install(name, exe, allow_any_path)?;
    if allow_any_path {
        eprintln!(
            "sluiced: warning: installed from {} without the safe-location check",
            exe.display()
        );
    }
    // Lock the data folder now; the daemon does it at every start too.
    let dir = datadir::data_dir();
    datadir::prepare(&dir, datadir::is_default())
        .with_context(|| format!("could not set up {}", dir.display()))?;
    Ok(())
}

/// What the GUI's Set up button runs: put the exe where the service may run
/// from (Program Files, unless it is already somewhere safe), then install
/// and start the service. Also repairs and upgrades an existing install.
fn setup_command(name: &str, allow_any_path: bool, dir: Option<&Path>) -> Result<()> {
    let exe = std::env::current_exe().context("could not find sluiced's own path")?;
    let plan = installpath::setup_destination(&exe, &installpath::install_roots(), dir)
        .map_err(|e| anyhow!(e))?;
    let target = match plan {
        SetupPlan::InPlace => exe,
        SetupPlan::CopyTo(destination) => {
            // Hold the source open against renames and writes, and check it
            // is the file this process is running, so what is copied into
            // Program Files is what the user approved at the UAC prompt.
            let (mut image, _) = open_own_image()?;
            copy_exe(name, &mut image, &destination)?;
            destination
        }
    };
    install_from(name, &target, allow_any_path)?;
    start(name)?;
    println!("Sluice is set up and running from {}.", target.display());
    Ok(())
}

/// Open `path` for reading and refuse every other process a write, a rename
/// or a delete while the handle lives. Windows lets a running exe be renamed
/// (only writes and deletes are blocked), so without this, someone who can
/// write the folder could swap the file under a path that was checked.
fn open_no_swap(path: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    // FILE_SHARE_READ and nothing else.
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(path)
}

/// The file this process is running, opened with `open_no_swap`, and its
/// path. Fails if the file at that path is not the one mapped into this
/// process, which means it was renamed and replaced after the process began.
/// Files are compared by identity (volume and file index), not by name, since
/// one file has several names (8.3 short names, `\\?\` paths) and the two
/// ways of asking Windows for it do not agree on which to give.
fn open_own_image() -> Result<(File, PathBuf)> {
    let path = std::env::current_exe().context("could not find sluiced's own path")?;
    let file = open_no_swap(&path)
        .with_context(|| format!("could not open {} for reading", path.display()))?;
    let running = open_mapped_image().context("could not open the running exe")?;
    if file_id(&file).context("could not identify the opened exe")?
        != file_id(&running).context("could not identify the running exe")?
    {
        bail!(
            "{} is not the file this process is running; it was replaced after it started",
            path.display()
        );
    }
    Ok((file, path))
}

/// The file mapped as this process's image, opened for attributes only.
fn open_mapped_image() -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    let nt = mapped_image_path()?;
    // FILE_READ_ATTRIBUTES, shared with everyone: this only asks who it is.
    std::fs::OpenOptions::new()
        .access_mode(0x80)
        .share_mode(7)
        .open(format!(r"\\?\GLOBALROOT{nt}"))
}

/// What names a file on a volume: the volume serial number and the file index.
fn file_id(file: &File) -> std::io::Result<(u32, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };

    // SAFETY: all-zero is a valid BY_HANDLE_FILE_INFORMATION.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is open and `info` is the structure it fills in.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    Ok((info.dwVolumeSerialNumber, index))
}

/// The NT path of the file mapped as this process's own image.
fn mapped_image_path() -> std::io::Result<String> {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::ProcessStatus::GetMappedFileNameW;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    // SAFETY: a null name asks for this process's own module (its exe).
    let base = unsafe { GetModuleHandleW(std::ptr::null()) };
    if base.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    let mut buffer = vec![0u16; 1024];
    loop {
        // SAFETY: `base` is the address of this process's image and `buffer`
        // is the length passed.
        let len = unsafe {
            GetMappedFileNameW(
                GetCurrentProcess(),
                base.cast_const(),
                buffer.as_mut_ptr(),
                buffer.len() as u32,
            )
        } as usize;
        match len {
            0 => return Err(std::io::Error::last_os_error()),
            n if n < buffer.len() - 1 => return Ok(String::from_utf16_lossy(&buffer[..n])),
            n => buffer.resize(n * 2, 0),
        }
    }
}

/// Copy the exe held in `image` to `to`, replacing an older exe there. A
/// service holds its exe open, so one that is installed is stopped first. The
/// copy lands beside the destination and is renamed over it, so the service
/// never has a half written exe to run.
fn copy_exe(name: &str, image: &mut File, to: &Path) -> Result<()> {
    if let Some(service) = open(name, ServiceAccess::STOP | ServiceAccess::QUERY_STATUS)? {
        stop_service(&service)?;
    }
    let folder = to.parent().context("the destination has no folder")?;
    std::fs::create_dir_all(folder)
        .with_context(|| format!("could not create {}", folder.display()))?;
    let partial = to.with_extension("exe.new");
    let copied = (|| -> std::io::Result<()> {
        let mut out = File::create(&partial)?;
        std::io::copy(image, &mut out)?;
        out.sync_all()
    })();
    if let Err(e) = copied {
        let _ = std::fs::remove_file(&partial);
        return Err(e)
            .with_context(|| format!("could not copy sluiced.exe to {}", partial.display()));
    }
    // The stopped service's process may still be letting go of the file.
    let began = Instant::now();
    loop {
        match std::fs::rename(&partial, to) {
            Ok(()) => return Ok(()),
            Err(e) if began.elapsed() < COPY_LIMIT && is_in_use(&e) => std::thread::sleep(POLL),
            Err(e) => {
                let _ = std::fs::remove_file(&partial);
                return Err(e).with_context(|| format!("could not replace {}", to.display()));
            }
        }
    }
}

/// How long to wait for a stopped service to release its exe.
const COPY_LIMIT: Duration = Duration::from_secs(10);

/// Sharing violation, access denied or user-mapped file: the exe is still open.
fn is_in_use(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5 | 32 | 1224))
}

fn uninstall_command(name: &str, purge_data: bool) -> Result<()> {
    let group = group_to_clear(name == SERVICE_NAME, datadir::is_default());
    // First, so that nothing failing below leaves the PC cut off. This also
    // keeps a later install from cutting it by surprise.
    if let Some(group) = group {
        if let Err(e) = lift_lockdown(group) {
            eprintln!("sluiced: warning: {e:#}");
        }
    }
    uninstall(name)?;
    println!("The {name} service is removed.");
    // The list stays with the history, so a later install brings the rules back.
    if let Some(group) = group {
        let mut limiter = WindowsLimiter::with_group(group);
        match limiter.remove_all() {
            Ok(0) => {}
            Ok(_) => println!("Removed Sluice's firewall rules and upload caps."),
            Err(e) => eprintln!("sluiced: warning: could not remove the rules from Windows: {e}"),
        }
        if limiter.lockdown_state().is_ok_and(|s| s != Lockdown::Off) {
            bail!("the network is still cut off: remove the two Sluice lockdown rules in Windows Firewall");
        }
    }
    if purge_data {
        if datadir::is_default() {
            let dir = datadir::data_dir();
            datadir::purge(&dir).with_context(|| format!("could not delete {}", dir.display()))?;
            println!("Deleted {}.", dir.display());
        } else {
            println!("SLUICE_DATA_DIR is set, so no data folder was deleted.");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use std::os::windows::fs::OpenOptionsExt;

    use windows_service::service::ServiceState;

    use super::*;

    #[test]
    fn a_limit_command_names_the_app_as_the_service_knows_it() {
        let app = AppId(r"c:\program files\a\b.exe".into());
        let typed = r"C:/Program Files/A/B.exe".to_owned();
        assert_eq!(
            limit_request(LimitCommand::Block(typed.clone())),
            Request::SetBlocked {
                app: app.clone(),
                blocked: true,
            }
        );
        assert_eq!(
            limit_request(LimitCommand::Unblock(typed.clone())),
            Request::SetBlocked {
                app: app.clone(),
                blocked: false,
            }
        );
        assert_eq!(
            limit_request(LimitCommand::Cap(typed.clone(), 125_000)),
            Request::SetCap {
                app: app.clone(),
                up_bps: Some(125_000),
            }
        );
        assert_eq!(
            limit_request(LimitCommand::Uncap(typed)),
            Request::SetCap { app, up_bps: None }
        );
        assert_eq!(
            limit_request(LimitCommand::Prompt(false)),
            Request::SetLimitPrompt { on: false }
        );
    }

    fn elevated() -> bool {
        crate::testutil::elevated_or_skip()
    }

    /// A service name of the test's own, removed again when dropped.
    struct TestService(String);

    impl TestService {
        fn new(label: &str) -> Self {
            Self(format!("SluiceTest-{label}-{}", std::process::id()))
        }
    }

    impl Drop for TestService {
        fn drop(&mut self) {
            let _ = uninstall(&self.0);
        }
    }

    fn this_exe() -> std::path::PathBuf {
        std::env::current_exe().unwrap()
    }

    #[test]
    fn an_open_image_cannot_be_renamed_or_written() {
        let dir = std::env::temp_dir().join(format!("sluiced-image-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.exe");
        std::fs::write(&file, b"image").unwrap();
        let held = open_no_swap(&file).unwrap();
        assert!(std::fs::rename(&file, dir.join("b.exe")).is_err());
        assert!(std::fs::OpenOptions::new().write(true).open(&file).is_err());
        assert!(std::fs::remove_file(&file).is_err());
        drop(held);
        std::fs::rename(&file, dir.join("b.exe")).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The same file reached by its 8.3 short name and its long name has one
    /// identity; another file has another. (CI's temp folder is `RUNNER~1`.)
    #[test]
    fn a_file_has_one_identity_under_its_short_and_long_names() {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;

        let dir = std::env::temp_dir().join(format!(
            "sluiced-identity-long-folder-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (
            dir.join("a-long-file-name.exe"),
            dir.join("b-long-file-name.exe"),
        );
        std::fs::write(&a, b"a").unwrap();
        std::fs::write(&b, b"b").unwrap();
        let wide: Vec<u16> = a.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut short = vec![0u16; 1024];
        // SAFETY: `wide` is NUL-terminated and `short` is the length passed.
        let n = unsafe { GetShortPathNameW(wide.as_ptr(), short.as_mut_ptr(), short.len() as u32) }
            as usize;
        assert!(n > 0, "no short name");
        let short = PathBuf::from(std::ffi::OsString::from_wide(&short[..n]));
        let open = |p: &Path| {
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(7)
                .open(p)
                .unwrap()
        };
        let long_id = file_id(&open(&a)).unwrap();
        assert_eq!(
            file_id(&open(&short)).unwrap(),
            long_id,
            "{}",
            short.display()
        );
        assert_ne!(file_id(&open(&b)).unwrap(), long_id);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The CI failure: a process started through an 8.3 short path has its
    /// image named in short form, and must still recognise its own file.
    #[test]
    fn own_image_is_recognised_when_started_by_a_short_path() {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;

        let wide: Vec<u16> = this_exe()
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect();
        let mut short = vec![0u16; 1024];
        // SAFETY: `wide` is NUL-terminated and `short` is the length passed.
        let n = unsafe { GetShortPathNameW(wide.as_ptr(), short.as_mut_ptr(), short.len() as u32) }
            as usize;
        assert!(n > 0, "no short name");
        let short = PathBuf::from(std::ffi::OsString::from_wide(&short[..n]));
        let out = std::process::Command::new(&short)
            .args(["service::tests::own_image_is_the_running_exe", "--exact"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "started as {}: {}{}",
            short.display(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed"));
    }

    #[test]
    fn own_image_is_the_running_exe() {
        let (image, path) = open_own_image().unwrap();
        assert_eq!(path, this_exe());
        assert_eq!(
            image.metadata().unwrap().len(),
            std::fs::metadata(this_exe()).unwrap().len()
        );
    }

    #[test]
    fn state_names() {
        let names: Vec<_> = [
            State::NotInstalled,
            State::Stopped,
            State::StartPending,
            State::Running,
            State::StopPending,
        ]
        .iter()
        .map(|s| s.as_str())
        .collect();
        assert_eq!(
            names,
            [
                "not_installed",
                "stopped",
                "start_pending",
                "running",
                "stop_pending"
            ]
        );
    }

    #[test]
    fn state_from_raw_maps_every_service_state() {
        assert_eq!(State::from_raw(ServiceState::Stopped), State::Stopped);
        assert_eq!(
            State::from_raw(ServiceState::StartPending),
            State::StartPending
        );
        assert_eq!(
            State::from_raw(ServiceState::ContinuePending),
            State::StartPending
        );
        assert_eq!(State::from_raw(ServiceState::Running), State::Running);
        assert_eq!(State::from_raw(ServiceState::Paused), State::Running);
        assert_eq!(State::from_raw(ServiceState::PausePending), State::Running);
        assert_eq!(
            State::from_raw(ServiceState::StopPending),
            State::StopPending
        );
    }

    #[test]
    fn only_the_pending_states_are_waited_out() {
        // A service that is starting or stopping refuses control requests
        // (ERROR_SERVICE_CANNOT_ACCEPT_CTRL), so stop, start and uninstall
        // wait for it to settle first.
        assert!(State::StartPending.is_pending());
        assert!(State::StopPending.is_pending());
        assert!(!State::Running.is_pending());
        assert!(!State::Stopped.is_pending());
        assert!(!State::NotInstalled.is_pending());
    }

    #[test]
    fn install_asks_for_the_start_right_that_restart_actions_need() {
        // ChangeServiceConfig2 with a restart action fails with access
        // denied unless the handle also has SERVICE_START.
        let access = install_access();
        assert!(access.contains(ServiceAccess::CHANGE_CONFIG | ServiceAccess::START));
    }

    #[test]
    fn repair_puts_the_service_back_on_local_system() {
        // `None` would mean "leave the account alone" on an existing service.
        let info = service_info("X", Path::new(r"C:\Program Files\Sluice\sluiced.exe"));
        assert_eq!(info.account_name, Some("LocalSystem".into()));
    }

    #[test]
    fn install_refuses_an_unsafe_path() {
        let err = install(
            "SluiceTest-unsafe",
            Path::new(r"C:\Users\x\sluiced.exe"),
            false,
        )
        .unwrap_err();
        let text = format!("{err:#}");
        assert!(text.contains("Program Files"), "{text}");
    }

    /// Works for a standard user too: query rights only.
    #[test]
    fn status_of_a_missing_service_needs_no_admin() {
        let name = format!("SluiceTest-missing-{}", std::process::id());
        assert_eq!(status(&name).unwrap(), State::NotInstalled);
    }

    #[test]
    fn install_then_status_is_stopped() {
        if !elevated() {
            return;
        }
        let svc = TestService::new("install");
        install(&svc.0, &this_exe(), true).unwrap();
        assert_eq!(status(&svc.0).unwrap(), State::Stopped);
    }

    #[test]
    fn install_twice_repairs() {
        if !elevated() {
            return;
        }
        let svc = TestService::new("twice");
        install(&svc.0, &this_exe(), true).unwrap();
        install(&svc.0, &this_exe(), true).unwrap();
        assert_eq!(status(&svc.0).unwrap(), State::Stopped);
    }

    #[test]
    fn registered_command_line_quotes_a_path_with_spaces() {
        if !elevated() {
            return;
        }
        let svc = TestService::new("quote");
        install(&svc.0, Path::new(r"C:\Some Folder\sluiced.exe"), true).unwrap();
        let line = registered_command_line(&svc.0).unwrap();
        assert_eq!(line, r#""C:\Some Folder\sluiced.exe" service"#);
    }

    #[test]
    fn uninstall_removes_it() {
        if !elevated() {
            return;
        }
        let svc = TestService::new("remove");
        install(&svc.0, &this_exe(), true).unwrap();
        uninstall(&svc.0).unwrap();
        assert_eq!(status(&svc.0).unwrap(), State::NotInstalled);
    }

    #[test]
    fn uninstall_when_missing_is_ok() {
        if !elevated() {
            return;
        }
        uninstall(&format!("SluiceTest-gone-{}", std::process::id())).unwrap();
    }

    #[test]
    fn start_and_stop_on_a_missing_service_say_it_is_not_installed() {
        if !elevated() {
            return;
        }
        let name = format!("SluiceTest-none-{}", std::process::id());
        for err in [start(&name).unwrap_err(), stop(&name).unwrap_err()] {
            assert!(format!("{err:#}").contains("not installed"), "{err:#}");
        }
    }

    #[test]
    fn stop_on_a_stopped_service_is_ok() {
        if !elevated() {
            return;
        }
        let svc = TestService::new("stopped");
        install(&svc.0, &this_exe(), true).unwrap();
        stop(&svc.0).unwrap();
    }
}
