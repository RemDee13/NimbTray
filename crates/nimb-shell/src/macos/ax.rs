//! What another program shows, through the accessibility of the system. Needs its permission.

use std::{ffi::c_void, ptr::NonNull};

use objc2_core_foundation::{
    CFArray, CFBoolean, CFRetained, CFRunLoop, CFRunLoopSource, CFString, CFType, CFTypeID,
    CGPoint, CGSize, kCFRunLoopDefaultMode,
};

/// `kAXErrorCannotComplete`: also the answer when the program needs longer than [`PATIENCE`].
const NO_ANSWER: i32 = -25204;
/// `kAXValueCGPointType`
const POINT: u32 = 1;
/// `kAXValueCGSizeType`
const SIZE: u32 = 2;
/// Seconds that a program has for an answer, so a frozen one does not freeze the caller.
const PATIENCE: f32 = 0.5;

type Changed = unsafe extern "C-unwind" fn(
    observer: NonNull<c_void>,
    element: NonNull<c_void>,
    name: NonNull<c_void>,
    context: *mut c_void,
);

// SAFETY: the declarations match `AXUIElement.h`, `AXValue.h` and `AXObserver`. Elements, values
// and observers are Core Foundation objects.
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C-unwind" {
    safe fn AXUIElementGetTypeID() -> CFTypeID;
    safe fn AXValueGetTypeID() -> CFTypeID;
    safe fn AXUIElementCreateApplication(process: i32) -> Option<NonNull<CFType>>;
    fn AXUIElementSetMessagingTimeout(element: &CFType, seconds: f32) -> i32;
    fn AXUIElementCopyMultipleAttributeValues(
        element: &CFType,
        names: &CFArray<CFString>,
        options: u32,
        values: *mut *mut CFArray<CFType>,
    ) -> i32;
    fn AXUIElementSetAttributeValue(element: &CFType, name: &CFString, value: &CFType) -> i32;
    fn AXUIElementCopyActionNames(element: &CFType, names: *mut *mut CFArray<CFType>) -> i32;
    fn AXUIElementPerformAction(element: &CFType, action: &CFString) -> i32;
    fn AXValueCreate(kind: u32, value: *const c_void) -> Option<NonNull<CFType>>;
    fn AXValueGetValue(value: &CFType, kind: u32, result: *mut c_void) -> u8;
    fn AXObserverCreate(process: i32, changed: Changed, observer: *mut *mut CFType) -> i32;
    fn AXObserverAddNotification(
        observer: &CFType,
        element: &CFType,
        name: &CFString,
        context: *mut c_void,
    ) -> i32;
    fn AXObserverGetRunLoopSource(observer: &CFType) -> NonNull<CFRunLoopSource>;
}

/// A program, one of its windows, or a part of one.
#[derive(Clone, PartialEq)]
pub(super) struct Element(CFRetained<CFType>);

/// What was asked of an element, in the same order. Nothing where it has no such value.
pub(super) struct Values(Vec<Option<CFRetained<CFType>>>);

impl Values {
    pub(super) fn text(&self, index: usize) -> String {
        let text = self.0.get(index).and_then(Option::as_ref);
        text.and_then(|text| text.downcast_ref::<CFString>())
            .map_or_else(String::new, ToString::to_string)
    }

    pub(super) fn elements(&self, index: usize) -> Vec<Element> {
        let list = self.0.get(index).and_then(Option::as_ref);
        let Some(list) = list.and_then(|list| list.downcast_ref::<CFArray>()) else {
            return Vec::new();
        };
        // SAFETY: arrays of the accessibility hold Core Foundation objects.
        let list = unsafe { list.cast_unchecked::<CFType>() };
        list.iter().filter_map(Element::known).collect()
    }

    pub(super) fn element(&self, index: usize) -> Option<Element> {
        Element::known(self.0.get(index)?.clone()?)
    }

    /// Nothing where it has no such value, which can mean something else than "no".
    pub(super) fn flag(&self, index: usize) -> Option<bool> {
        let flag = self.0.get(index)?.as_ref()?.downcast_ref::<CFBoolean>()?;
        Some(flag.as_bool())
    }

    pub(super) fn point(&self, index: usize) -> Option<CGPoint> {
        let mut point = CGPoint::ZERO;
        // SAFETY: the result has room for a point.
        unsafe { self.read(index, POINT, (&raw mut point).cast()) }.then_some(point)
    }

    pub(super) fn size(&self, index: usize) -> Option<CGSize> {
        let mut size = CGSize::ZERO;
        // SAFETY: the result has room for a size.
        unsafe { self.read(index, SIZE, (&raw mut size).cast()) }.then_some(size)
    }

    /// # Safety
    ///
    /// `result` has room for a value of this kind.
    unsafe fn read(&self, index: usize, kind: u32, result: *mut c_void) -> bool {
        let Some(value) = self.0.get(index).and_then(Option::as_ref) else { return false };
        // SAFETY: this is a value of the accessibility, and the caller has room for the result. The
        // function writes nothing if the value is of another kind.
        type_of(value) == AXValueGetTypeID() && unsafe { AXValueGetValue(value, kind, result) } != 0
    }
}

fn type_of(object: &CFType) -> CFTypeID {
    objc2_core_foundation::CFGetTypeID(Some(object))
}

impl Element {
    pub(super) fn program(process: i32) -> Option<Self> {
        let element = AXUIElementCreateApplication(process)?;
        // SAFETY: the caller owns what a function with "Create" returns.
        let element = unsafe { CFRetained::from_raw(element) };
        // SAFETY: it is an element. The time counts for everything that comes from it as well.
        unsafe { AXUIElementSetMessagingTimeout(&element, PATIENCE) };
        Some(Self(element))
    }

    fn known(object: CFRetained<CFType>) -> Option<Self> {
        (type_of(&object) == AXUIElementGetTypeID()).then_some(Self(object))
    }

    /// All at once, because every question goes to the other program and back.
    pub(super) fn values(&self, names: &[&'static str]) -> Values {
        let names: Vec<_> = names.iter().map(|name| CFString::from_static_str(name)).collect();
        let mut values = std::ptr::null_mut();
        // SAFETY: the names are strings, and the result is written to a local variable.
        let status = unsafe {
            let names = CFArray::from_retained_objects(&names);
            AXUIElementCopyMultipleAttributeValues(&self.0, &names, 0, &raw mut values)
        };
        // SAFETY: after a success the caller owns the array.
        let values = NonNull::new(values).map(|values| unsafe { CFRetained::from_raw(values) });
        let values = values.filter(|_| status == 0);
        Values(values.map_or_else(Vec::new, |values| values.iter().map(Some).collect()))
    }

    pub(super) fn position(&self) -> Option<CGPoint> {
        self.values(&["AXPosition"]).point(0)
    }

    pub(super) fn set_position(&self, point: CGPoint) -> bool {
        // SAFETY: the pointer leads to a point, which the function copies.
        let value = unsafe { AXValueCreate(POINT, (&raw const point).cast()) };
        self.set_value("AXPosition", value)
    }

    pub(super) fn set_size(&self, size: CGSize) -> bool {
        // SAFETY: the pointer leads to a size, which the function copies.
        let value = unsafe { AXValueCreate(SIZE, (&raw const size).cast()) };
        self.set_value("AXSize", value)
    }

    /// `value` comes from a function with "Create", so it belongs to this one.
    fn set_value(&self, name: &'static str, value: Option<NonNull<CFType>>) -> bool {
        // SAFETY: the caller owns what a function with "Create" returns.
        let Some(value) = value.map(|value| unsafe { CFRetained::from_raw(value) }) else {
            return false;
        };
        let name = CFString::from_static_str(name);
        // SAFETY: a value of another kind than the name needs is refused.
        unsafe { AXUIElementSetAttributeValue(&self.0, &name, &value) == 0 }
    }

    pub(super) fn actions(&self) -> Vec<String> {
        let mut names = std::ptr::null_mut();
        // SAFETY: the result is written to a local variable.
        let status = unsafe { AXUIElementCopyActionNames(&self.0, &raw mut names) };
        // SAFETY: after a success the caller owns the array.
        let names = NonNull::new(names).map(|names| unsafe { CFRetained::from_raw(names) });
        let Some(names) = names.filter(|_| status == 0) else { return Vec::new() };
        let names = names.iter();
        names.filter_map(|name| Some(name.downcast_ref::<CFString>()?.to_string())).collect()
    }

    /// A program that starts something long gives no answer in time, and does it all the same.
    pub(super) fn perform(&self, action: &str) -> bool {
        let action = CFString::from_str(action);
        // SAFETY: an unknown action is refused.
        matches!(unsafe { AXUIElementPerformAction(&self.0, &action) }, 0 | NO_ANSWER)
    }
}

/// Calls a function of the thread that has made it, whenever something changes in a program.
pub(super) struct Observer {
    /// The source belongs to it.
    _observer: CFRetained<CFType>,
    source: CFRetained<CFRunLoopSource>,
    run_loop: CFRetained<CFRunLoop>,
}

impl Observer {
    /// `None` without the permission, or when the program does not answer yet.
    pub(super) fn new(
        process: i32,
        program: &Element,
        names: &[&'static str],
        changed: Changed,
    ) -> Option<Self> {
        let run_loop = CFRunLoop::current()?;
        let mut observer = std::ptr::null_mut();
        // SAFETY: the result is written to a local variable.
        let status = unsafe { AXObserverCreate(process, changed, &raw mut observer) };
        // SAFETY: after a success the caller owns the observer.
        let observer = unsafe { CFRetained::from_raw(NonNull::new(observer)?) };
        if status != 0 {
            return None;
        }
        for name in names {
            let name = CFString::from_static_str(name);
            let context = std::ptr::null_mut();
            // SAFETY: both objects have the right kind, and the function needs no context.
            let status =
                unsafe { AXObserverAddNotification(&observer, &program.0, &name, context) };
            if status != 0 {
                return None;
            }
        }
        // SAFETY: the source belongs to the observer, so it needs a reference of its own.
        let source = unsafe { CFRetained::retain(AXObserverGetRunLoopSource(&observer)) };
        // SAFETY: the constant is set by the system before any code runs.
        run_loop.add_source(Some(&source), unsafe { kCFRunLoopDefaultMode });
        Some(Self { _observer: observer, source, run_loop })
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        // SAFETY: the constant is set by the system before any code runs.
        self.run_loop.remove_source(Some(&self.source), unsafe { kCFRunLoopDefaultMode });
    }
}
