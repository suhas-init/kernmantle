//! Only local transports. Look up running owners first to avoid activation in doctor.
use anyhow::{ensure, Context, Result};
use async_io::Timer;
use futures_lite::future;
use std::{env, future::Future, time::Duration};
use zbus::{Connection, Message};

pub fn bounded<T>(ms: u64, op: impl Future<Output = Result<T>>) -> Result<T> {
    async_io::block_on(future::or(op, async move {
        let end = std::time::Instant::now() + Duration::from_millis(ms);
        loop {
            ensure!(!crate::cancelled(), "cancelled");
            ensure!(
                std::time::Instant::now() < end,
                "desktop operation timed out"
            );
            Timer::after(Duration::from_millis(20)).await;
        }
    }))
}

pub async fn connect(address: &str) -> Result<Connection> {
    ensure!(
        (address.starts_with("unix:path=/") || address.starts_with("unix:abstract="))
            && !address.contains(';'),
        "local session bus required"
    );
    zbus::connection::Builder::address(address)?
        .max_queued(8)
        .method_timeout(Duration::from_millis(500))
        .build()
        .await
        .context("bus unavailable")
}
pub async fn session() -> Result<Connection> {
    let address = env::var("DBUS_SESSION_BUS_ADDRESS")
        .or_else(|_| env::var("XDG_RUNTIME_DIR").map(|d| format!("unix:path={d}/bus")))?;
    connect(&address).await
}
pub fn checked(msg: Message) -> Result<Message> {
    ensure!(msg.body().len() <= 65536, "oversized desktop response");
    Ok(msg)
}
pub async fn names(c: &Connection) -> Result<Vec<String>> {
    Ok(checked(
        c.call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "ListNames",
            &(),
        )
        .await?,
    )?
    .body()
    .deserialize()?)
}
pub async fn owner(c: &Connection, name: &str) -> Result<String> {
    Ok(c.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "GetNameOwner",
        &name,
    )
    .await?
    .body()
    .deserialize()?)
}
pub async fn a11y(c: &Connection) -> Result<Connection> {
    let service = owner(c, "org.a11y.Bus")
        .await
        .context("accessibility service inactive")?;
    let address: String = checked(
        c.call_method(
            Some(service.as_str()),
            "/org/a11y/bus",
            Some("org.a11y.Bus"),
            "GetAddress",
            &(),
        )
        .await?,
    )?
    .body()
    .deserialize()?;
    connect(&address).await
}
