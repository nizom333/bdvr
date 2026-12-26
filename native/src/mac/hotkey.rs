//! ⌃⌥Пробел поверх любой программы. Берётся через Carbon: только он не требует «Универсального доступа».
use std::ffi::c_void;
use std::ptr;

use gpui::{App, AsyncApp};
use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};

use crate::quick;

/// Значения из HIToolbox: Events.h (kVK_Space, controlKey, optionKey) и CarbonEvents.h.
const SPACE: u32 = 49;
const CONTROL_OPTION: u32 = 1 << 12 | 1 << 11;
const EXCLUSIVE: u32 = 1;
const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const PRESSED: u32 = 5;

#[repr(C)]
struct EventType {
    class: u32,
    kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct KeyId {
    signature: u32,
    id: u32,
}

type Handler = extern "C-unwind" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

// SAFETY: подписи — как в CarbonEvents.h и CarbonEventsCore.h: OSStatus — i32, UInt32 и OptionBits — u32,
// ItemCount — unsigned long, остальное — указатели.
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C-unwind" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: Handler,
        count: usize,
        kinds: *const EventType,
        data: *mut c_void,
        handle: *mut *mut c_void,
    ) -> i32;
    fn RegisterEventHotKey(
        code: u32,
        modifiers: u32,
        id: KeyId,
        target: *mut c_void,
        options: u32,
        handle: *mut *mut c_void,
    ) -> i32;
    fn CopySymbolicHotKeys(all: *mut *mut NSArray<NSDictionary<NSString, NSNumber>>) -> i32;
}

extern "C-unwind" fn pressed(_: *mut c_void, _: *mut c_void, data: *mut c_void) -> i32 {
    // SAFETY: `data` — AsyncApp, отданный в `claim` навсегда; Carbon зовёт на главном потоке, где он и живёт.
    let cx = unsafe { &*data.cast::<AsyncApp>() };
    cx.spawn(async move |cx| cx.update(quick::call)).detach();
    0
}

/// Держит ли сочетание сама система: `RegisterEventHotKey` об этом не говорит, а нажатие до нас не дойдёт.
fn systems() -> bool {
    let mut all = ptr::null_mut();
    // SAFETY: функция кладёт в `all` массив словарей, и он наш: отпускает его Retained.
    let all = unsafe {
        if CopySymbolicHotKeys(&mut all) != 0 {
            return false;
        }
        Retained::from_raw(all)
    };
    let value = |key: &NSDictionary<NSString, NSNumber>, name: &str| {
        key.objectForKey(&NSString::from_str(name)).map(|n| n.unsignedIntValue())
    };
    all.is_some_and(|all| {
        all.iter().any(|key| {
            value(&key, "kHISymbolicHotKeyEnabled") == Some(1)
                && value(&key, "kHISymbolicHotKeyCode") == Some(SPACE)
                && value(&key, "kHISymbolicHotKeyModifiers") == Some(CONTROL_OPTION)
        })
    })
}

/// Берёт сочетание до конца работы; `false` — оно занято.
pub(super) fn claim(cx: &App) -> bool {
    if systems() {
        return false;
    }
    let kind = EventType { class: KEYBOARD, kind: PRESSED };
    let id = KeyId { signature: u32::from_be_bytes(*b"bdvr"), id: 1 };
    let mut key = ptr::null_mut();
    // SAFETY: зовётся на главном потоке (есть `App`); `kind` нужен только на время вызова, `data` не освобождается
    // никогда, как и обработчик; `key` — место под ответ.
    unsafe {
        let target = GetApplicationEventTarget();
        if RegisterEventHotKey(SPACE, CONTROL_OPTION, id, target, EXCLUSIVE, &mut key) != 0 {
            return false;
        }
        let data = Box::into_raw(Box::new(cx.to_async())).cast();
        InstallEventHandler(target, pressed, 1, &kind, data, ptr::null_mut()) == 0
    }
}
