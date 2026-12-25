//! The WMI brightness classes, which exist for built-in displays only. One
//! worker thread owns the connection. Change events queue work for it.

use nimb_core::support::Support;
use windows::Win32::Foundation::S_FALSE;
use windows::Win32::System::{
    Com::{
        CLSCTX_INPROC_SERVER, CoCreateInstance, CoSetProxyBlanket, EOAC_NONE,
        RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, SAFEARRAY,
    },
    Ole::{SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound},
    Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE},
    Variant::{VAR_CHANGE_FLAGS, VARIANT, VT_ARRAY, VT_UI1, VariantChangeType},
    Wmi::{
        IWbemClassObject, IWbemLocator, IWbemObjectSink, IWbemObjectSink_Impl, IWbemServices,
        WBEM_E_NOT_SUPPORTED, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY,
        WBEM_FLAG_RETURN_WBEM_COMPLETE, WbemLocator,
    },
};
use windows_core::{BSTR, HRESULT, PCWSTR, Ref, implement, w};

use super::windows_level;
use crate::{
    Callback, Error, Result,
    com::{Com, os},
    worker::{Poster, Worker},
};

/// Limit for one answer from the WMI service.
const TIMEOUT_MS: i32 = 5_000;

const LEVEL_QUERY: &str =
    "SELECT CurrentBrightness, Level FROM WmiMonitorBrightness WHERE Active = TRUE";
const METHODS_QUERY: &str = "SELECT * FROM WmiMonitorBrightnessMethods WHERE Active = TRUE";
const EVENT_QUERY: &str = "SELECT * FROM WmiMonitorBrightnessEvent";

pub(super) fn support() -> Support {
    // The interface belongs to a thread with COM, and the caller may have none.
    let probe = Worker::spawn("nimbtray-brightness-probe", |_: Poster<()>| {
        let com = Com::new()?;
        let result = Connection::new().and_then(|connection| connection.level());
        drop(com);
        result.map(drop)
    });
    match probe {
        Ok(_) => Support::Full,
        Err(error) => Support::Unavailable(error.to_string()),
    }
}

pub(super) struct Backend {
    worker: Worker<State>,
    reports_changes: bool,
}

impl Backend {
    pub(super) fn new(on_change: Callback<f32>) -> Result<Self> {
        let worker =
            Worker::spawn("nimbtray-brightness", move |poster| State::new(on_change, poster))?;
        let reports_changes = worker.call(|state| Ok(state.events.is_some()))?;
        Ok(Self { worker, reports_changes })
    }

    pub(super) fn level(&self) -> Result<f32> {
        self.worker.call(|state| state.connection.level())
    }

    pub(super) fn set_level(&self, level: f32) -> Result<()> {
        self.worker.call(move |state| state.set_level(level))
    }

    pub(super) fn reports_changes(&self) -> bool {
        self.reports_changes
    }
}

/// Fields are dropped from top to bottom: COM has to stay ready until the end.
struct State {
    on_change: Callback<f32>,
    last: f32,
    /// `None` if the service refused the subscription. The control still works.
    events: Option<Events>,
    /// Filled on the first change, because reading alone does not need it.
    setter: Option<Setter>,
    connection: Connection,
    _com: Com,
}

impl State {
    fn new(on_change: Callback<f32>, poster: Poster<Self>) -> Result<Self> {
        let com = Com::new()?;
        let connection = Connection::new()?;
        // Fails here on a computer without an adjustable display.
        connection.level()?;
        let events = Events::new(&connection.0, poster).ok();
        let last = connection.level()?;
        Ok(Self { on_change, last, events, setter: None, connection, _com: com })
    }

    fn set_level(&mut self, level: f32) -> Result<()> {
        let setter = match &mut self.setter {
            Some(setter) => setter,
            empty => empty.insert(Setter::new(&self.connection)?),
        };
        setter.set(&self.connection.0, level)
    }

    fn changed(&mut self) {
        let Ok(level) = self.connection.level() else { return };
        if self.last != level {
            self.last = level;
            (self.on_change)(level);
        }
    }
}

/// A connection to the `ROOT\WMI` namespace.
struct Connection(IWbemServices);

impl Connection {
    fn new() -> Result<Self> {
        // SAFETY: COM is ready on this thread.
        let locator: IWbemLocator =
            unsafe { CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER) }
                .map_err(os("CoCreateInstance(WbemLocator)"))?;
        let (namespace, none) = (BSTR::from("ROOT\\WMI"), BSTR::new());
        // SAFETY: the strings outlive the call. Empty ones mean the current user.
        let services =
            unsafe { locator.ConnectServer(&namespace, &none, &none, &none, 0, &none, None) }
                .map_err(os("IWbemLocator::ConnectServer"))?;
        // SAFETY: a valid proxy. The service acts as the current user.
        unsafe {
            CoSetProxyBlanket(
                &services,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                PCWSTR::null(),
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )
        }
        .map_err(os("CoSetProxyBlanket"))?;
        Ok(Self(services))
    }

    fn level(&self) -> Result<f32> {
        let percent = property(&self.first(LEVEL_QUERY)?, w!("CurrentBrightness"))?;
        let percent = u32::try_from(&percent).map_err(os("WmiMonitorBrightness"))?;
        Ok(windows_level::from_percent(percent.min(100) as u8))
    }

    /// The first object a query returns.
    fn first(&self, query: &str) -> Result<IWbemClassObject> {
        // SAFETY: a valid interface, and the strings outlive the call.
        let objects = unsafe {
            self.0.ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(query),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
        }
        .map_err(os("IWbemServices::ExecQuery"))?;
        let mut found = [None];
        let mut count = 0;
        // SAFETY: the array and the counter outlive the call.
        let result = unsafe { objects.Next(TIMEOUT_MS, &mut found, &mut count) };
        let [object] = found;
        match object {
            Some(object) if result.is_ok() => Ok(object),
            // A desktop answers with "not supported" or with an empty list.
            _ if result == HRESULT(WBEM_E_NOT_SUPPORTED.0) || result == S_FALSE => {
                Err(Error::unavailable("There is no built-in display with adjustable brightness"))
            }
            // Includes the success code for a timeout.
            _ => Err(Error::Os { call: "IEnumWbemClassObject::Next", code: result.0 }),
        }
    }
}

/// What a call of `WmiSetBrightness` needs.
struct Setter {
    path: BSTR,
    parameters: IWbemClassObject,
    /// Percent values the display supports.
    steps: Vec<u8>,
}

impl Setter {
    fn new(connection: &Connection) -> Result<Self> {
        let path = property(&connection.first(METHODS_QUERY)?, w!("__PATH"))?;
        let path = BSTR::try_from(&path).map_err(os("WmiMonitorBrightnessMethods"))?;
        let steps = bytes(&property(&connection.first(LEVEL_QUERY)?, w!("Level"))?);

        let mut class = None;
        // SAFETY: a valid interface, and all arguments outlive the call.
        unsafe {
            connection.0.GetObject(
                &BSTR::from("WmiMonitorBrightnessMethods"),
                WBEM_FLAG_RETURN_WBEM_COMPLETE,
                None,
                Some(&mut class),
                None,
            )
        }
        .map_err(os("IWbemServices::GetObject"))?;
        let class = class.ok_or_else(missing_method)?;
        let mut signature = None;
        // SAFETY: a valid interface. The output signature is optional.
        unsafe { class.GetMethod(w!("WmiSetBrightness"), 0, &mut signature, std::ptr::null_mut()) }
            .map_err(os("IWbemClassObject::GetMethod"))?;
        // SAFETY: a valid interface.
        let parameters = unsafe { signature.ok_or_else(missing_method)?.SpawnInstance(0) }
            .map_err(os("IWbemClassObject::SpawnInstance"))?;
        Ok(Self { path, parameters, steps })
    }

    fn set(&self, services: &IWbemServices, level: f32) -> Result<()> {
        let percent = windows_level::to_percent(level, &self.steps);
        let mut brightness = VARIANT::default();
        // SAFETY: both values outlive the call.
        unsafe {
            VariantChangeType(
                &mut brightness,
                &VARIANT::from(i32::from(percent)),
                VAR_CHANGE_FLAGS(0),
                VT_UI1,
            )
        }
        .map_err(os("VariantChangeType"))?;
        for (name, value) in [
            // Seconds to reach the new level.
            (w!("Timeout"), VARIANT::from(0_i32)),
            (w!("Brightness"), brightness),
        ] {
            // SAFETY: a valid interface, and the name and the value outlive the call.
            unsafe { self.parameters.Put(name, 0, &value, 0) }
                .map_err(os("IWbemClassObject::Put"))?;
        }
        // SAFETY: a valid interface, and all arguments outlive the call.
        unsafe {
            services.ExecMethod(
                &self.path,
                &BSTR::from("WmiSetBrightness"),
                WBEM_FLAG_RETURN_WBEM_COMPLETE,
                None,
                &self.parameters,
                None,
                None,
            )
        }
        .map_err(os("WmiSetBrightness"))
    }
}

fn missing_method() -> Error {
    Error::unavailable("The display driver has no method to change the brightness")
}

/// Asynchronous, so the service calls us and no thread has to wait for events.
struct Events {
    services: IWbemServices,
    sink: IWbemObjectSink,
}

impl Events {
    fn new(services: &IWbemServices, poster: Poster<State>) -> Result<Self> {
        let sink: IWbemObjectSink = Sink { poster }.into();
        // SAFETY: a valid interface, the strings outlive the call, and the
        // service holds its own reference to the sink.
        unsafe {
            services.ExecNotificationQueryAsync(
                &BSTR::from("WQL"),
                &BSTR::from(EVENT_QUERY),
                WBEM_FLAG_RETURN_WBEM_COMPLETE,
                None,
                &sink,
            )
        }
        .map_err(os("IWbemServices::ExecNotificationQueryAsync"))?;
        Ok(Self { services: services.clone(), sink })
    }
}

impl Drop for Events {
    fn drop(&mut self) {
        // SAFETY: the same sink was registered in `new`.
        let _ = unsafe { self.services.CancelAsyncCall(&self.sink) };
    }
}

#[implement(IWbemObjectSink)]
struct Sink {
    poster: Poster<State>,
}

impl IWbemObjectSink_Impl for Sink_Impl {
    fn Indicate(
        &self,
        _count: i32,
        _objects: *const Option<IWbemClassObject>,
    ) -> windows_core::Result<()> {
        // The event is only a signal. The worker reads the level itself.
        self.poster.post(State::changed);
        Ok(())
    }

    fn SetStatus(
        &self,
        _flags: i32,
        _result: HRESULT,
        _text: &BSTR,
        _object: Ref<IWbemClassObject>,
    ) -> windows_core::Result<()> {
        Ok(())
    }
}

fn property(object: &IWbemClassObject, name: PCWSTR) -> Result<VARIANT> {
    let mut value = VARIANT::default();
    // SAFETY: a valid interface, and the name and the value outlive the call.
    unsafe { object.Get(name, 0, &mut value, None, None) }.map_err(os("IWbemClassObject::Get"))?;
    Ok(value)
}

/// Reads an array of bytes. Returns nothing for any other type.
fn bytes(value: &VARIANT) -> Vec<u8> {
    if value.vt() != VT_ARRAY | VT_UI1 {
        return Vec::new();
    }
    // SAFETY: the type says that the value holds an array, which lives as long as `value`.
    let array: *const SAFEARRAY = unsafe { value.Anonymous.Anonymous.Anonymous.parray };
    // SAFETY: a valid array with one dimension.
    let bounds = unsafe { (SafeArrayGetLBound(array, 1), SafeArrayGetUBound(array, 1)) };
    let (Ok(first), Ok(last)) = bounds else { return Vec::new() };
    (first..=last)
        .filter_map(|index| {
            let mut byte = 0_u8;
            // SAFETY: the index is within the bounds, and the elements are bytes.
            unsafe { SafeArrayGetElement(array, &index, (&raw mut byte).cast()) }.ok()?;
            Some(byte)
        })
        .collect()
}
