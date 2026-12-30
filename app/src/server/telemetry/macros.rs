//! warp-cn-lite: telemetry dispatch macros neutralized (no-op).

#[macro_export]
macro_rules! send_telemetry_sync_from_ctx {
    ($($arg:expr_2021),* $(,)?) => {{
        $(let _ = &$arg;)*
    }};
}

#[macro_export]
macro_rules! send_telemetry_sync_from_app_ctx {
    ($($arg:expr_2021),* $(,)?) => {{
        $(let _ = &$arg;)*
    }};
}

#[macro_export]
macro_rules! send_telemetry_on_executor {
    ($($arg:expr_2021),* $(,)?) => {{
        $(let _ = &$arg;)*
    }};
}
