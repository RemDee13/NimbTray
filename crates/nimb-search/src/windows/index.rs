//! The index of the system. It knows the text of documents, usually those of the libraries only.
//!
//! It answers through the data objects of Windows, which every version of it has.

use std::path::{Path, PathBuf};

use nimb_core::search::fit::Wanted;
use windows::{
    Win32::System::{
        Com::{
            CLSCTX_INPROC_SERVER, CLSIDFromProgID, COINIT_MULTITHREADED, CoCreateInstance,
            CoInitializeEx, CoUninitialize, DISPATCH_FLAGS, DISPATCH_METHOD, DISPATCH_PROPERTYGET,
            DISPPARAMS, IDispatch,
        },
        Variant::VARIANT,
    },
    core::{BSTR, GUID, HSTRING, PCWSTR, Result, w},
};

use crate::sql;

const INDEX: &str = "Provider=Search.CollatorDSO;Extended Properties='Application=Windows';";

pub fn with_text(wanted: &Wanted, home: &Path, most: usize) -> Vec<PathBuf> {
    sql::with_text(wanted, home, most).map(|question| ask(&question)).unwrap_or_default()
}

pub fn with_name(wanted: &Wanted, home: &Path, most: usize) -> Vec<PathBuf> {
    sql::with_name(wanted, home, most).map(|question| ask(&question)).unwrap_or_default()
}

/// Nothing at all if the user has switched the index off.
fn ask(question: &str) -> Vec<PathBuf> {
    let _com = Com::start();
    rows(question).map(|answer| sql::paths(&answer)).unwrap_or_default()
}

/// The objects of Windows live between the two calls.
struct Com(bool);

impl Com {
    fn start() -> Self {
        // SAFETY: this thread belongs to the search, and `drop` ends what was started here.
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: it belongs to the call in `start`, and every object was released before.
            unsafe { CoUninitialize() };
        }
    }
}

fn rows(question: &str) -> Result<String> {
    // SAFETY: the name is a constant that ends with a zero, and nobody is outside of the object.
    let connection: IDispatch = unsafe {
        let class = CLSIDFromProgID(w!("ADODB.Connection"))?;
        CoCreateInstance(&class, None, CLSCTX_INPROC_SERVER)?
    };
    call(&connection, "Open", DISPATCH_METHOD, vec![INDEX.into()])?;
    let rows = call(&connection, "Execute", DISPATCH_METHOD, vec![question.into()])?;
    let rows = IDispatch::try_from(&rows)?;
    // It is an error to ask for the text of no rows.
    let is_empty = bool::try_from(&call(&rows, "EOF", DISPATCH_PROPERTYGET, Vec::new())?)?;
    if is_empty {
        return Ok(String::new());
    }
    // All of them as one text, with a line for each.
    let (clip, all) = (VARIANT::from(2_i32), VARIANT::from(-1_i32));
    let text =
        call(&rows, "GetString", DISPATCH_METHOD, vec![clip, all, "\t".into(), "\n".into()])?;
    Ok(BSTR::try_from(&text)?.to_string())
}

/// Calls something by its name.
fn call(
    object: &IDispatch,
    name: &str,
    how: DISPATCH_FLAGS,
    mut values: Vec<VARIANT>,
) -> Result<VARIANT> {
    // The last one comes first.
    values.reverse();
    let name = HSTRING::from(name);
    let words = DISPPARAMS {
        rgvarg: values.as_mut_ptr(),
        cArgs: values.len().try_into().unwrap_or(0),
        ..DISPPARAMS::default()
    };
    let (mut id, mut answer) = (0, VARIANT::default());
    // SAFETY: the name, the values and the place for the answer live until the call is over, and
    // the numbers say how many there are.
    unsafe {
        object.GetIDsOfNames(&GUID::zeroed(), &PCWSTR(name.as_ptr()), 1, 0, &mut id)?;
        object.Invoke(id, &GUID::zeroed(), 0, how, &words, Some(&mut answer), None, None)?;
    }
    Ok(answer)
}
