#[cfg(not(debug_assertions))]
mod discord;
mod external;
mod internal;

use std::{env, path::Path};
use tokio::net::{TcpListener, UnixListener};

/// Template environment, abstracting over autoreload (debug) and embedded (release).
#[derive(Clone)]
pub struct JinjaEnv {
    #[cfg(debug_assertions)]
    inner: std::sync::Arc<minijinja_autoreload::AutoReloader>,
    #[cfg(not(debug_assertions))]
    inner: minijinja::Environment<'static>,
}

impl JinjaEnv {
    pub fn render(&self, name: &str, ctx: impl Into<minijinja::Value>) -> String {
        #[cfg(debug_assertions)]
        {
            let env = self
                .inner
                .acquire_env()
                .expect("failed to acquire jinja env");
            env.get_template(name).unwrap().render(ctx).unwrap()
        }
        #[cfg(not(debug_assertions))]
        {
            self.inner.get_template(name).unwrap().render(ctx).unwrap()
        }
    }
}

pub fn make_jinja() -> JinjaEnv {
    #[cfg(debug_assertions)]
    {
        let reloader = minijinja_autoreload::AutoReloader::new(|notifier| {
            let mut env = minijinja::Environment::new();
            notifier.watch_path("templates", true);
            env.set_loader(minijinja::path_loader("templates"));
            Ok(env)
        });
        JinjaEnv {
            inner: std::sync::Arc::new(reloader),
        }
    }
    #[cfg(not(debug_assertions))]
    {
        let mut env = minijinja::Environment::new();
        env.add_template(
            "hn/index.jinja",
            include_str!("../templates/hn/index.jinja"),
        )
        .unwrap();
        env.add_template(
            "hn/rating_group.jinja",
            include_str!("../templates/hn/rating_group.jinja"),
        )
        .unwrap();
        env.add_template(
            "rss/index.jinja",
            include_str!("../templates/rss/index.jinja"),
        )
        .unwrap();
        JinjaEnv { inner: env }
    }
}

#[derive(Debug)]
pub enum Listener {
    Tcp(TcpListener),
    Unix(UnixListener),
}

impl Listener {
    async fn bind(host: &str, port: &str) -> anyhow::Result<Listener> {
        let address = if host.starts_with("unix://") {
            host.to_string()
        } else {
            format!("{host}:{port}")
        };

        match address.strip_prefix("unix://") {
            Some(path) =>  {
                let path = Path::new(path);

                if path.exists() {
                    tokio::fs::remove_file(path).await?;
                }

                let inner = UnixListener::bind(path)?;
                Ok(Listener::Unix(inner))
            }
            None => {
                let inner = TcpListener::bind(address).await?;
                Ok(Listener::Tcp(inner))
            }
        }
    }

    async fn serve(self, router: axum::Router) -> anyhow::Result<()> {
        match self {
            Listener::Tcp(listener) => {
                axum::serve(listener, router).await?;
            },
            Listener::Unix(listener) => {
                axum::serve(listener, router).await?;
            },
        };

        Ok(())
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    #[cfg(not(debug_assertions))]
    let _discord = tokio::spawn(discord::run());

    let external_listener = {
        let external_host = env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
        let external_port = env::var("PORT").unwrap_or_else(|_| "3000".to_string());
        Listener::bind(&external_host, &external_port).await?
    };

    let internal_listener = {
        let internal_host = env::var("HOST_INTERNAL").unwrap_or_else(|_| "127.0.0.1".to_string());
        let internal_port = env::var("PORT_INTERNAL").unwrap_or_else(|_| "3001".to_string());
        Listener::bind(&internal_host, &internal_port).await?
    };

    println!("External server running on {:?}", external_listener);
    println!("Internal server running on {:?}", internal_listener);

    let state_dir = env::var("STATE_DIRECTORY").unwrap_or_else(|_| ".".to_string());
    let db_url = format!("sqlite:{}/hn.db?mode=rwc", state_dir);

    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(5)
        .connect(&db_url)
        .await
        .expect("Failed to create sqlite pool");

    sqlx::migrate!()
        .run(&pool)
        .await
        .expect("Failed to run migrations");

    let jinja = make_jinja();
    let external_server = external_listener.serve(external::router(jinja.clone()));
    let internal_server = internal_listener.serve(internal::router(pool, jinja));

    tokio::select! {
        res = external_server => res.expect("External server failed"),
        res = internal_server => res.expect("Internal server failed"),
    }

    Ok(())
}
