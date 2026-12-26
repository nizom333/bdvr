//! «Открывать при входе в Mac»: служба SMAppService, она есть с macOS 13.
use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::{NSBundle, NSError};

use super::words;

// SAFETY: объявлений внутри нет, подключается только сама библиотека системы: она несёт класс SMAppService.
#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}

/// Значения SMAppServiceStatus из ServiceManagement/SMAppService.h.
const ENABLED: isize = 1;
const NEEDS_APPROVAL: isize = 2;

/// Записывает программу во вход в Mac или убирает её оттуда; уже сделанное не повторяет.
pub(super) fn set(on: bool) -> Result<(), String> {
    // Без bdvr.app вокруг служба записала бы не ту программу.
    let bundled = NSBundle::mainBundle().bundleIdentifier().is_some();
    let class = AnyClass::get(c"SMAppService").filter(|_| bundled);
    let Some(class) = class else { return if on { Err(words::LOGIN_BUNDLE.into()) } else { Ok(()) } };
    // SAFETY: `+mainAppService` без аргументов возвращает объект SMAppService и никогда nil.
    let service: Retained<AnyObject> = unsafe { msg_send![class, mainAppService] };
    // SAFETY: `-status` без аргументов возвращает SMAppServiceStatus, это NSInteger.
    let status = || -> isize { unsafe { msg_send![&*service, status] } };
    let done: Result<(), Retained<NSError>> = match (on, status()) {
        (true, ENABLED | NEEDS_APPROVAL) => Ok(()),
        // SAFETY: метод берёт одно место под NSError и возвращает BOOL: такой вид msg_send! и ждёт у `_`.
        (true, _) => unsafe { msg_send![&*service, registerAndReturnError: _] },
        // SAFETY: то же, что у registerAndReturnError.
        (false, ENABLED | NEEDS_APPROVAL) => unsafe { msg_send![&*service, unregisterAndReturnError: _] },
        (false, _) => Ok(()),
    };
    // Запрет человека в настройках системы приходит и ошибкой, и состоянием: важнее сказать, где он снимается.
    if on && status() == NEEDS_APPROVAL {
        return Err(words::LOGIN_ALLOW.into());
    }
    done.map_err(|e| e.localizedDescription().to_string())
}
