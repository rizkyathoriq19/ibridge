use futures_util::future::{Either, select};
use serde::Serialize;
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};
use tauri::{AppHandle, Emitter};
use tokio::{
    sync::{Mutex, oneshot},
    time::timeout,
};
use zbus::{Connection, DBusError, Proxy, interface, message::Header, zvariant::ObjectPath};

const AGENT_PATH: &str = "/org/ibridge/PairingAgent";
const CALL: Duration = Duration::from_secs(8);
static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairStatus {
    phase: &'static str,
    name: String,
    passkey: Option<String>,
    prompt_id: Option<u64>,
    message: Option<String>,
    error: Option<String>,
}
struct PairState {
    id: u64,
    status: PairStatus,
    answer: Option<oneshot::Sender<bool>>,
    cancel: Option<oneshot::Sender<()>>,
}
static PAIR: Mutex<PairState> = Mutex::const_new(PairState {
    id: 0,
    status: PairStatus {
        phase: "idle",
        name: String::new(),
        passkey: None,
        prompt_id: None,
        message: None,
        error: None,
    },
    answer: None,
    cancel: None,
});
fn changed(app: &AppHandle) {
    let _ = app.emit("pairing-changed", ());
}

#[derive(Debug, DBusError)]
#[zbus(prefix = "org.bluez.Error")]
enum AgentError {
    Rejected(String),
    Canceled(String),
    #[zbus(error)]
    ZBus(zbus::Error),
}
struct Agent {
    app: AppHandle,
    id: u64,
    target: String,
    owner: String,
}
impl Agent {
    fn authorized(&self, header: &Header<'_>) -> bool {
        header
            .sender()
            .is_some_and(|sender| sender.as_str() == self.owner.as_str())
    }
    async fn abort(&self) {
        let mut state = PAIR.lock().await;
        if state.id != self.id {
            return;
        }
        if let Some(tx) = state.answer.take() {
            let _ = tx.send(false);
        }
        if let Some(tx) = state.cancel.take() {
            let _ = tx.send(());
        }
        state.status.phase = "canceling";
        state.status.passkey = None;
        state.status.prompt_id = None;
        drop(state);
        changed(&self.app);
    }
}

#[interface(name = "org.bluez.Agent1")]
impl Agent {
    async fn request_confirmation(
        &self,
        device: ObjectPath<'_>,
        passkey: u32,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), AgentError> {
        if !self.authorized(&header) || device.as_str() != self.target.as_str() || passkey > 999999
        {
            return Err(AgentError::Rejected("Unexpected pairing request".into()));
        }
        let prompt = NEXT.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut state = PAIR.lock().await;
            if state.id != self.id || state.status.phase != "pairing" || state.answer.is_some() {
                return Err(AgentError::Canceled("No active pairing request".into()));
            }
            state.status.phase = "confirm";
            state.status.passkey = Some(format!("{passkey:06}"));
            state.status.prompt_id = Some(prompt);
            state.answer = Some(tx);
        }
        changed(&self.app);
        let answer = timeout(Duration::from_secs(30), rx).await;
        {
            let mut state = PAIR.lock().await;
            if state.id == self.id && state.status.prompt_id == Some(prompt) {
                state.answer = None;
                state.status.prompt_id = None;
                state.status.passkey = None;
                state.status.phase = "pairing";
            }
        }
        changed(&self.app);
        match answer {
            Ok(Ok(true)) => Ok(()),
            Ok(Ok(false)) => Err(AgentError::Rejected("User rejected pairing".into())),
            _ => Err(AgentError::Canceled("Confirmation expired".into())),
        }
    }
    async fn cancel(&self, #[zbus(header)] header: Header<'_>) -> Result<(), AgentError> {
        if !self.authorized(&header) {
            return Err(AgentError::Rejected("Invalid sender".into()));
        }
        self.abort().await;
        Ok(())
    }
    async fn release(&self, #[zbus(header)] header: Header<'_>) -> Result<(), AgentError> {
        if !self.authorized(&header) {
            return Err(AgentError::Rejected("Invalid sender".into()));
        }
        self.abort().await;
        Ok(())
    }
    fn request_pin_code(&self, _device: ObjectPath<'_>) -> Result<String, AgentError> {
        Err(AgentError::Rejected(
            "PIN entry is not supported yet".into(),
        ))
    }
    fn request_passkey(&self, _device: ObjectPath<'_>) -> Result<u32, AgentError> {
        Err(AgentError::Rejected(
            "Passkey entry is not supported yet".into(),
        ))
    }
    fn display_pin_code(
        &self,
        _device: ObjectPath<'_>,
        _pincode: String,
    ) -> Result<(), AgentError> {
        Err(AgentError::Rejected(
            "PIN display is not supported yet".into(),
        ))
    }
    fn display_passkey(
        &self,
        _device: ObjectPath<'_>,
        _passkey: u32,
        _entered: u16,
    ) -> Result<(), AgentError> {
        Err(AgentError::Rejected(
            "Passkey display is not supported yet".into(),
        ))
    }
    fn request_authorization(&self, _device: ObjectPath<'_>) -> Result<(), AgentError> {
        Err(AgentError::Rejected(
            "Unverified pairing is not supported".into(),
        ))
    }
    fn authorize_service(&self, _device: ObjectPath<'_>, _uuid: String) -> Result<(), AgentError> {
        Err(AgentError::Rejected(
            "Automatic service authorization is not supported".into(),
        ))
    }
}

#[tauri::command]
pub async fn get_pairing_status() -> PairStatus {
    PAIR.lock().await.status.clone()
}

#[tauri::command]
pub async fn answer_pairing(app: AppHandle, prompt_id: u64, accept: bool) -> Result<(), String> {
    let mut state = PAIR.lock().await;
    if state.status.phase != "confirm" || state.status.prompt_id != Some(prompt_id) {
        return Err("Pairing prompt is no longer active".into());
    }
    let tx = state.answer.take().ok_or("Pairing prompt expired")?;
    state.status.phase = "pairing";
    state.status.prompt_id = None;
    state.status.passkey = None;
    tx.send(accept)
        .map_err(|_| "Pairing prompt expired".to_owned())?;
    drop(state);
    changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn cancel_pairing(app: AppHandle) -> Result<(), String> {
    let mut state = PAIR.lock().await;
    if let Some(tx) = state.cancel.take() {
        state.status.phase = "canceling";
        state.status.prompt_id = None;
        state.status.passkey = None;
        if let Some(answer) = state.answer.take() {
            let _ = answer.send(false);
        }
        let _ = tx.send(());
    }
    drop(state);
    changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn start_pairing(app: AppHandle, id: String, trust: bool) -> Result<(), String> {
    let operation = crate::device::SELECTION_LOCK
        .try_lock()
        .map_err(|_| "Stop scanning or wait for the current device operation first")?;
    // Resolve the path from BlueZ, never use a frontend-supplied arbitrary object.
    let devices = timeout(CALL, crate::device::list_devices())
        .await
        .map_err(|_| "Device lookup timed out")??;
    let target = devices
        .into_iter()
        .find(|d| d.id == id && !d.selected && !d.paired)
        .ok_or("Choose a known, unpaired device other than the current target")?;
    let mut state = PAIR.lock().await;
    if state.status.phase != "idle" {
        return Err("Pairing already active".into());
    }
    let run = NEXT.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = oneshot::channel();
    state.id = run;
    state.status = PairStatus {
        phase: "starting",
        name: target.name,
        passkey: None,
        prompt_id: None,
        message: None,
        error: None,
    };
    state.cancel = Some(tx);
    drop(state);
    changed(&app);
    tauri::async_runtime::spawn(async move {
        let _operation = operation;
        let result = run_pair(&app, run, id, trust, rx).await;
        let mut state = PAIR.lock().await;
        state.answer = None;
        state.cancel = None;
        state.status.phase = "idle";
        state.status.passkey = None;
        state.status.prompt_id = None;
        match result {
            Ok(message) => state.status.message = Some(message),
            Err(error) => state.status.error = Some(error),
        }
        drop(state);
        changed(&app);
        let _ = app.emit("device-changed", ());
    });
    Ok(())
}

async fn run_pair(
    app: &AppHandle,
    run: u64,
    id: String,
    trust: bool,
    cancel: oneshot::Receiver<()>,
) -> Result<String, String> {
    let connection = timeout(CALL, Connection::system())
        .await
        .map_err(|_| "System bus timed out")?
        .map_err(|e| e.to_string())?;
    let result = pair_on_bus(app, run, &connection, &id, trust, cancel).await;
    // A dedicated connection ensures agent ownership does not survive this operation.
    let closed = timeout(CALL, connection.close()).await;
    match (result, closed) {
        (Err(e), _) => Err(e),
        (Ok(s), Ok(Ok(()))) => Ok(s),
        (Ok(_), _) => Err(
            "Pairing finished but agent cleanup could not be confirmed; inspect Known devices"
                .into(),
        ),
    }
}

async fn pair_on_bus(
    app: &AppHandle,
    run: u64,
    connection: &Connection,
    id: &str,
    trust: bool,
    mut cancel: oneshot::Receiver<()>,
) -> Result<String, String> {
    let bus = Proxy::new(
        connection,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
    )
    .await
    .map_err(|e| e.to_string())?;
    let owner: String = timeout(CALL, bus.call("GetNameOwner", &("org.bluez",)))
        .await
        .map_err(|_| "BlueZ owner lookup timed out")?
        .map_err(|e| e.to_string())?;
    let device = Proxy::new(connection, owner.as_str(), id, "org.bluez.Device1")
        .await
        .map_err(|e| e.to_string())?;
    let blocked: bool = timeout(CALL, device.get_property("Blocked"))
        .await
        .map_err(|_| "Device lookup timed out")?
        .map_err(|e| e.to_string())?;
    let paired: bool = timeout(CALL, device.get_property("Paired"))
        .await
        .map_err(|_| "Device lookup timed out")?
        .map_err(|e| e.to_string())?;
    if blocked || paired {
        return Err("Device is blocked or already paired".into());
    }
    let agent = Agent {
        app: app.clone(),
        id: run,
        target: id.to_owned(),
        owner: owner.clone(),
    };
    connection
        .object_server()
        .at(AGENT_PATH, agent)
        .await
        .map_err(|e| e.to_string())?;
    let manager = Proxy::new(
        connection,
        owner.as_str(),
        "/org/bluez",
        "org.bluez.AgentManager1",
    )
    .await
    .map_err(|e| e.to_string())?;
    let path = ObjectPath::try_from(AGENT_PATH).map_err(|e| e.to_string())?;
    timeout(
        CALL,
        manager.call::<_, _, ()>("RegisterAgent", &(&path, "DisplayYesNo")),
    )
    .await
    .map_err(|_| "RegisterAgent timed out")?
    .map_err(|e| e.to_string())?;
    let result: Result<String, String> = async {
        if cancel.try_recv().is_ok() {
            return Err("Pairing canceled".into());
        }
        {
            let mut state = PAIR.lock().await;
            if state.status.phase == "canceling" {
                return Err("Pairing canceled".into());
            }
            state.status.phase = "pairing";
        }
        changed(app);
        let result = {
            let pair = Box::pin(timeout(
                Duration::from_secs(90),
                device.call::<_, _, ()>("Pair", &()),
            ));
            let stop = Box::pin(&mut cancel);
            match select(pair, stop).await {
                Either::Left((Ok(Ok(())), _)) => Ok(()),
                Either::Left((Ok(Err(e)), _)) => Err(e.to_string()),
                Either::Left((Err(_), _)) => Err("Pairing timed out".into()),
                Either::Right(_) => Err("Pairing canceled".into()),
            }
        };
        if let Err(e) = result {
            let _ = timeout(CALL, device.call::<_, _, ()>("CancelPairing", &())).await;
            return Err(e);
        }
        let props = Proxy::new(
            connection,
            owner.as_str(),
            id,
            "org.freedesktop.DBus.Properties",
        )
        .await
        .map_err(|e| e.to_string())?;
        let value: zbus::zvariant::OwnedValue =
            timeout(CALL, props.call("Get", &("org.bluez.Device1", "Paired")))
                .await
                .map_err(|_| "Pairing verification timed out")?
                .map_err(|e| e.to_string())?;
        let paired = bool::try_from(value).map_err(|e| e.to_string())?;
        if !paired {
            return Err("BlueZ did not confirm pairing".into());
        }
        if trust {
            if cancel.try_recv().is_ok() {
                return Ok("Paired; trust skipped because cancellation was requested.".into());
            }
            timeout(CALL, device.set_property("Trusted", true))
                .await
                .map_err(|_| "Paired, but setting trust timed out")?
                .map_err(|e| format!("Paired, but trust failed: {e}"))?;
            Ok(
                "Paired and marked trusted. Target unchanged; choose Select device if eligible."
                    .into(),
            )
        } else {
            Ok("Paired. Target unchanged. Trust was not requested.".into())
        }
    }
    .await;
    let _ = timeout(CALL, manager.call::<_, _, ()>("UnregisterAgent", &(&path,))).await;
    result
}
