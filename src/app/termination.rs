#[cfg(target_os = "macos")]
use objc::runtime::{Class, Imp, Object, Sel, YES, class_addMethod};
use std::cell::RefCell;

// AppKit calls this on the main thread. GPUI 0.2.2 exposes willTerminate,
// which is already too late to cancel a Dock quit. Register before launch.
thread_local! {
    static GUARD: RefCell<Option<Box<dyn Fn()>>> = RefCell::new(None);
}

pub fn guard(request: impl Fn() + 'static) {
    GUARD.with(|slot| *slot.borrow_mut() = Some(Box::new(request)));
}

pub fn clear() {
    GUARD.with(|slot| slot.borrow_mut().take());
}
pub fn request() {
    should_terminate();
}

fn should_terminate() -> usize {
    GUARD.with(|slot| match slot.borrow().as_ref() {
        None => 1, // NSTerminateNow
        Some(request) => {
            request(); // schedule a fresh quit after the asynchronous prompt
            0 // NSTerminateCancel
        }
    })
}

#[cfg(target_os = "macos")]
extern "C" fn check(_: *mut Object, _: Sel, _: *mut Object) -> usize {
    std::panic::catch_unwind(should_terminate).unwrap_or(0)
}

#[cfg(target_os = "macos")]
pub fn install() {
    let class = Class::get("GPUIApplicationDelegate").expect("GPUI delegate");
    // NSApplicationTerminateReply is NSUInteger on 64-bit macOS.
    let added = unsafe {
        let imp = std::mem::transmute::<extern "C" fn(*mut Object, Sel, *mut Object) -> usize, Imp>(
            check,
        );
        class_addMethod(
            std::ptr::from_ref(class).cast_mut(),
            Sel::register("applicationShouldTerminate:"),
            imp,
            c"Q@:@".as_ptr(),
        )
    };
    assert_eq!(added, YES, "cannot install quit handler");
}

#[cfg(target_os = "macos")]
#[test]
fn native_quit_waits_for_approval() {
    install();
    let called = std::rc::Rc::new(std::cell::Cell::new(false));
    let flag = called.clone();
    guard(move || flag.set(true));
    assert_eq!(should_terminate(), 0);
    assert!(called.get());
    clear();
    assert_eq!(should_terminate(), 1);
}
