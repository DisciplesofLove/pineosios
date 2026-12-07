//! JNI entry points for the Android app: `org.pineos.app.PineNative`.
//!
//! ```kotlin
//! object PineNative {
//!     external fun start(runtimeDir: String, platform: PlatformBridge): Boolean
//!     external fun call(service: String, method: String, paramsJson: String): String
//!     external fun uiPage(): String
//!     external fun uiAction(actionJson: String): String
//! }
//! interface PlatformBridge { fun call(method: String, argsJson: String): String }
//! ```
//! `PlatformBridge.call` returns `{"ok": ...}` or `{"error": "..."}`.
use crate::{parse_reply, start, Runtime};
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jstring, JNI_FALSE, JNI_TRUE};
use jni::{JNIEnv, JavaVM};
use pine_hal::host::Platform;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;

struct JniPlatform { vm: JavaVM, bridge: GlobalRef }

impl JniPlatform {
    fn invoke(&self, method: &str, args: &str) -> jni::errors::Result<String> {
        let mut env = self.vm.attach_current_thread_permanently()?;
        let m = env.new_string(method)?;
        let a = env.new_string(args)?;
        let r = env.call_method(
            self.bridge.as_obj(),
            "call",
            "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            &[JValue::Object(&m), JValue::Object(&a)],
        );
        if env.exception_check()? {
            env.exception_describe()?;
            env.exception_clear()?;
        }
        let obj = r?.l()?;
        let js = JString::from(obj);
        let s: String = env.get_string(&js)?.into();
        Ok(s)
    }
}

impl Platform for JniPlatform {
    fn name(&self) -> &str { "android" }
    fn call(&self, method: &str, args: Value) -> crate::Result<Value> {
        match self.invoke(method, &args.to_string()) {
            Ok(reply) => parse_reply(method, Some(reply)),
            Err(e) => Err(format!("{method}: the app failed ({e})")),
        }
    }
}

fn jstr(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(Into::into).unwrap_or_default()
}

fn ret(env: &mut JNIEnv, s: String) -> jstring {
    env.new_string(s).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

fn rt() -> &'static Runtime { crate::runtime().unwrap_or_else(|| start(None, None)) }

#[no_mangle]
pub extern "system" fn Java_org_pineos_app_PineNative_start<'l>(
    mut env: JNIEnv<'l>, _c: JClass<'l>, dir: JString<'l>, bridge: JObject<'l>,
) -> jboolean {
    let dir = PathBuf::from(jstr(&mut env, &dir));
    let (Ok(vm), Ok(bridge)) = (env.get_java_vm(), env.new_global_ref(bridge)) else { return JNI_FALSE };
    start(Some(Arc::new(JniPlatform { vm, bridge })), Some(dir));
    JNI_TRUE
}

#[no_mangle]
pub extern "system" fn Java_org_pineos_app_PineNative_call<'l>(
    mut env: JNIEnv<'l>, _c: JClass<'l>, service: JString<'l>, method: JString<'l>, params: JString<'l>,
) -> jstring {
    let (s, m, p) = (jstr(&mut env, &service), jstr(&mut env, &method), jstr(&mut env, &params));
    let params = serde_json::from_str(&p).unwrap_or(Value::Null);
    let resp = serde_json::to_string(&rt().call(&s, &m, params)).unwrap();
    ret(&mut env, resp)
}

#[no_mangle]
pub extern "system" fn Java_org_pineos_app_PineNative_uiPage<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>) -> jstring {
    let page = rt().ui_page();
    ret(&mut env, page)
}

#[no_mangle]
pub extern "system" fn Java_org_pineos_app_PineNative_uiAction<'l>(
    mut env: JNIEnv<'l>, _c: JClass<'l>, action: JString<'l>,
) -> jstring {
    let a = jstr(&mut env, &action);
    let html = rt().ui_action(&a);
    ret(&mut env, html)
}
