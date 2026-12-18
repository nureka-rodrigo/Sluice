//! `sluiced` as a Windows service: register it, start and stop it, ask for
//! its state. The service manager (SCM) runs the daemon itself from the
//! command line registered here (see `run_as_service`).
//!
//! The commands that change the service need administrator rights; `status`
//! only asks the SCM for query rights, so any user can run it.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use windows_service::service::{
    Service, ServiceAccess, ServiceAction, ServiceActionType, ServiceErrorControl,
    ServiceFailureActions, ServiceFailureResetPeriod, ServiceInfo, ServiceStartType, ServiceState,
    ServiceType,
};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};

use crate::cli::{Command, EXIT_FAILED, EXIT_NEEDS_ADMIN, EXIT_OK, EXIT_USAGE};
use crate::{datadir, installpath};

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
        // LocalSystem: ETW and the pipe owner check assume it.
        account_name: None,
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
    let service = match manager.open_service(name, ServiceAccess::CHANGE_CONFIG) {
        Ok(service) => {
            service
                .change_config(&info)
                .context("could not update the service")?;
            service
        }
        Err(e) if code(&e) == Some(DOES_NOT_EXIST) => manager
            .create_service(&info, ServiceAccess::CHANGE_CONFIG)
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
    if matches!(state_of(&service)?, State::Running | State::StartPending) {
        return wait_running(&service);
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
    if state_of(service)? == State::Stopped {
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

fn install_command(name: &str, allow_any_path: bool) -> Result<()> {
    let exe = std::env::current_exe().context("could not find sluiced's own path")?;
    install(name, &exe, allow_any_path)?;
    if allow_any_path {
        eprintln!(
            "sluiced: warning: installed from {} without the safe-location check",
            exe.display()
        );
    }
    // Lock the data folder now; the daemon does it at every start too.
    if datadir::is_default() {
        if let Err(e) = datadir::secure(&datadir::data_dir()) {
            eprintln!("sluiced: warning: could not lock down the data folder: {e}");
        }
    }
    println!("The {name} service is installed. Start it with `sluiced start`.");
    Ok(())
}

fn uninstall_command(name: &str, purge_data: bool) -> Result<()> {
    uninstall(name)?;
    println!("The {name} service is removed.");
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

    use windows_service::service::ServiceState;

    use super::*;

    fn elevated() -> bool {
        let yes = sluice_ipc::transport::is_elevated().unwrap();
        if !yes {
            eprintln!("skipped: needs an elevated terminal");
        }
        yes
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
