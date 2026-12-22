// SPDX-License-Identifier: GPL-2.0-or-later
//! The functions `app.darkhub.Native` calls, and the calls back into Kotlin.
//!
//! `start` opens one native WhatsApp account and returns a handle; every update comes back through
//! `Callback.onUpdate(kind, payload)`: "js" (run in the account's chat page), "unread", "login",
//! "notify", "chats" and "unreadchats" (JSON). `send` passes on what the chat page asks for.

use crate::native::{self, Session, Update};
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::jlong;
use jni::{JNIEnv, JavaVM};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

static VM: OnceLock<JavaVM> = OnceLock::new();
static HOST: OnceLock<GlobalRef> = OnceLock::new();
static SESSIONS: OnceLock<Mutex<HashMap<jlong, Session>>> = OnceLock::new();
static NEXT: Mutex<jlong> = Mutex::new(1);

fn sessions() -> &'static Mutex<HashMap<jlong, Session>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn text(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(|s| s.into()).unwrap_or_default()
}

/// Java objects one call makes (the text passed, the answer). The engine's threads stay attached
/// for good, so without a frame around each call these would pile up until Android stops the app.
const FRAME: i32 = 8;

/// Calls `Host.<method>(String)` on the Kotlin side, from any thread.
pub fn call_host(method: &str, arg: &str) {
    let (Some(vm), Some(host)) = (VM.get(), HOST.get()) else { return };
    let Ok(mut env) = vm.attach_current_thread_permanently() else { return };
    let _ = env.with_local_frame(FRAME, |env| -> jni::errors::Result<()> {
        let r = env.new_string(arg).and_then(|a| env.call_method(host.as_obj(), method, "(Ljava/lang/String;)V", &[JValue::Object(&a)]));
        let _ = env.exception_clear();
        r.map(|_| ())
    });
}

/// Calls a `Host` method that answers with text (empty when all went well).
pub fn call_host_text(method: &str, arg: &str) -> String {
    let (Some(vm), Some(host)) = (VM.get(), HOST.get()) else { return "DarkHub isn't ready yet.".into() };
    let Ok(mut env) = vm.attach_current_thread_permanently() else { return "DarkHub isn't ready yet.".into() };
    let out = env.with_local_frame(FRAME, |env| -> jni::errors::Result<String> {
        let r = env.new_string(arg).and_then(|a| {
            let o = env.call_method(host.as_obj(), method, "(Ljava/lang/String;)Ljava/lang/String;", &[JValue::Object(&a)])?.l()?;
            if o.is_null() {
                return Ok(String::new());
            }
            let js = JString::from(o);
            env.get_string(&js).map(String::from)
        });
        let _ = env.exception_clear();
        r
    });
    out.unwrap_or_else(|_| "Something went wrong with the microphone.".into())
}

/// `Native.init(downloads: String, host: Host)`: once, when the app starts.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_darkhub_Native_init(mut env: JNIEnv, _class: JClass, downloads: JString, host: JObject) {
    if let Ok(vm) = env.get_java_vm() {
        let _ = VM.set(vm);
    }
    if let Ok(g) = env.new_global_ref(host) {
        let _ = HOST.set(g);
    }
    let d = text(&mut env, &downloads);
    crate::host::set_download_folder(d.into());
}

/// `Native.start(dir: String, deviceName: String, callback: Callback): Long`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_darkhub_Native_start(mut env: JNIEnv, _class: JClass, dir: JString, name: JString, callback: JObject) -> jlong {
    let dir = text(&mut env, &dir);
    let name = text(&mut env, &name);
    let (Ok(vm), Ok(cb)) = (env.get_java_vm(), env.new_global_ref(callback)) else { return 0 };
    let vm = Arc::new(vm);
    let sink: native::Sink = Arc::new(move |u: Update| {
        let (kind, payload) = match u {
            Update::Js(js) => ("js", js),
            Update::Unread(n) => ("unread", n.to_string()),
            Update::NeedsLogin(b) => ("login", b.to_string()),
            Update::Notify { nid, chat, title, body, .. } => ("notify", serde_json::json!({ "nid": nid, "chat": chat, "title": title, "body": body }).to_string()),
            Update::UnreadChats(v) => ("unreadchats", v.to_string()),
            Update::Chats(v) => ("chats", v.to_string()),
        };
        let Ok(mut env) = vm.attach_current_thread_permanently() else { return };
        let _ = env.with_local_frame(FRAME, |env| -> jni::errors::Result<()> {
            let k = env.new_string(kind)?;
            let p = env.new_string(payload)?;
            let r = env.call_method(cb.as_obj(), "onUpdate", "(Ljava/lang/String;Ljava/lang/String;)V", &[JValue::Object(&k), JValue::Object(&p)]);
            let _ = env.exception_clear();
            r.map(|_| ())
        });
        let _ = env.exception_clear();
    });
    let session = Session::start(dir.into(), name, sink);
    let mut next = NEXT.lock().unwrap_or_else(|e| e.into_inner());
    let id = *next;
    *next += 1;
    sessions().lock().unwrap_or_else(|e| e.into_inner()).insert(id, session);
    id
}

/// `Native.send(handle: Long, message: String)`: a message from the account's chat page.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_darkhub_Native_send(mut env: JNIEnv, _class: JClass, handle: jlong, message: JString) {
    let msg = text(&mut env, &message);
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&msg) else { return };
    let Some(cmd) = native::command(&v) else { return };
    if let Some(s) = sessions().lock().unwrap_or_else(|e| e.into_inner()).get(&handle) {
        s.send(cmd);
    }
}

/// `Native.logout(handle: Long)`: log out and show a new code to link again.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_darkhub_Native_logout(_env: JNIEnv, _class: JClass, handle: jlong) {
    if let Some(s) = sessions().lock().unwrap_or_else(|e| e.into_inner()).get(&handle) {
        s.send(native::Cmd::Logout);
    }
}

/// `Native.forget(handle: Long)`: the account is being removed; it also leaves the phone's
/// "Linked devices" list.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_darkhub_Native_forget(_env: JNIEnv, _class: JClass, handle: jlong) {
    if let Some(s) = sessions().lock().unwrap_or_else(|e| e.into_inner()).remove(&handle) {
        s.send(native::Cmd::Forget);
    }
}

/// `Native.stop(handle: Long)`: the account is closed (or removed).
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_darkhub_Native_stop(_env: JNIEnv, _class: JClass, handle: jlong) {
    sessions().lock().unwrap_or_else(|e| e.into_inner()).remove(&handle);
}

/// `Native.version(): String`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_darkhub_Native_version<'a>(env: JNIEnv<'a>, _class: JClass<'a>) -> JString<'a> {
    env.new_string(env!("CARGO_PKG_VERSION")).unwrap_or_default()
}
