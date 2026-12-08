// PineOS C interface (crates/pine-mobile/src/ffi.rs). Used by the iOS app.
// Every char* returned by pineos_* is owned by the caller: release it with
// pineos_free. Calls may block, so make them off the main thread.
#ifndef PINEOS_H
#define PINEOS_H

#ifdef __cplusplus
extern "C" {
#endif

// Hardware callbacks the app implements. They may be called from any
// thread. `call` receives a bus method name ("phone.dial", "sms.send",
// "wifi.scan", "power.battery", ...) and JSON arguments, and returns a
// NUL-terminated JSON reply: {"ok": <value>} or {"error": "<sentence>"}.
// PineOS passes that reply to `free_reply` when it is done with it.
typedef struct PinePlatform {
    void *ctx;
    const char *name;  // "ios"
    char *(*call)(void *ctx, const char *method, const char *args_json);
    void (*free_reply)(void *ctx, char *reply);
} PinePlatform;

// Start PineOS, or hand a running one a new platform. runtime_dir: a
// writable app directory. platform may be NULL (simulated hardware).
int pineos_start(const char *runtime_dir, const PinePlatform *platform);

// One bus call, e.g. ("power", "battery", "null"). Returns the JSON response.
char *pineos_call(const char *service, const char *method, const char *params_json);

// The shell as a complete HTML page for a WKWebView.
char *pineos_ui_page(void);

// Apply an action posted by the page; returns HTML for pine.render(...).
char *pineos_ui_action(const char *action_json);

// Ask Joy without the screen (Siri). Returns {"said": "...", "open": bool}.
char *pineos_ask(const char *text);

void pineos_free(char *s);

#ifdef __cplusplus
}
#endif
#endif
