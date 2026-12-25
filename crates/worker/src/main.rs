//! Checks recorded crate versions and stores the results.
//!
//! Jobs live in Postgres. One loop creates the missing ones, another claims
//! them and runs a limited number at once. What does the checking, and where,
//! is up to the [`Runner`].

mod config;
mod download;
mod queue;
mod runner;

use std::{path::PathBuf, sync::Arc, time::Duration};

use anyhow::{Context, Result, ensure};
use clap::Parser;
use queue::{Checker, Job, Queue};
use reqwest::Client;
use runner::{Runner, RunnerKind};
use secrecy::ExposeSecret;
use tokio::{
    process::Command,
    signal::unix::{SignalKind, signal},
    sync::Semaphore,
    task::{JoinError, JoinSet},
    time::{MissedTickBehavior, interval, sleep, timeout},
};
use tokio_util::sync::CancellationToken;
use tracing::{Instrument, error, info, info_span, warn};
use tracing_subscriber::EnvFilter;
use verifier::{Report, ValidatorKind};

/// Bump when a change to the verifier or its environment can change results.
/// Every version is then checked again.
const ENV_REV: i32 = 1;

/// How often to create missing jobs and look for lost ones.
const MAINTENANCE_INTERVAL: Duration = Duration::from_secs(60);

/// How long to wait when there's nothing to do.
const POLL_INTERVAL: Duration = Duration::from_secs(5);

/// Check recorded crate versions and store the results.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    /// Config file. Optional, every setting has a default.
    #[arg(long, env = "WORKER_CONFIG", default_value = "worker.toml")]
    config: PathBuf,
    /// How to validate crates
    #[arg(long, value_enum, default_value_t = ValidatorKind::Repackage)]
    validator: ValidatorKind,
    /// Where to run the verifier
    #[arg(long, value_enum, default_value_t = RunnerKind::Process)]
    runner: RunnerKind,
}

struct Worker {
    queue: Queue,
    runner: Box<dyn Runner>,
    client: Client,
    job_timeout: Duration,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let args = Args::parse();
    let config = config::load(&args.config)?;
    let url = config
        .database
        .url
        .context("database url not set. Use WORKER__DATABASE__URL")?;
    let config = config.worker;
    ensure!(config.max_jobs > 0, "worker.max_jobs must be at least 1");

    let checker = Checker {
        validator: args.validator.name(),
        toolchain: cargo_version().await?,
        env_rev: ENV_REV,
    };
    info!(?checker, max_jobs = config.max_jobs, "starting");

    let job_timeout = config.job_timeout();
    let worker = Arc::new(Worker {
        runner: args.runner.runner(&config, args.validator)?,
        client: Client::builder()
            .user_agent(concat!("crate-verify-worker/", env!("CARGO_PKG_VERSION")))
            .build()
            .context("creating HTTP client")?,
        queue: Queue::new(
            db::connect(url.expose_secret()).await?,
            checker,
            job_timeout,
            config.max_attempts,
        ),
        job_timeout,
    });

    let shutdown = Shutdown::listen()?;
    let maintenance = tokio::spawn(maintain(Arc::clone(&worker), shutdown.stop.clone()));
    let mut jobs = run_jobs(&worker, config.max_jobs, &shutdown.stop).await?;

    reap(&mut jobs);
    info!(running = jobs.len(), "stopping, waiting for running jobs");
    let finish = async {
        while let Some(finished) = jobs.join_next().await {
            log_panic(finished);
        }
        log_panic(maintenance.await);
    };
    tokio::select! {
        () = finish => info!("done"),
        () = shutdown.quit.cancelled() => warn!("quitting without waiting, running jobs will be retried"),
    }
    Ok(())
}

/// Create missing jobs and recover lost ones, until `stop`.
async fn maintain(worker: Arc<Worker>, stop: CancellationToken) {
    let mut interval = interval(MAINTENANCE_INTERVAL);
    interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            biased;
            () = stop.cancelled() => return,
            _ = interval.tick() => {}
        }
        match worker.queue.recover().await {
            Ok(0) => {}
            Ok(jobs) => warn!(jobs, "recovered jobs with an expired lease"),
            Err(e) => error!("{e:#}"),
        }
        match worker.queue.enqueue().await {
            Ok(0) => {}
            Ok(jobs) => info!(jobs, "created jobs"),
            Err(e) => error!("{e:#}"),
        }
    }
}

/// Claim and run jobs until `stop`. Returns the ones still running.
async fn run_jobs(
    worker: &Arc<Worker>,
    max_jobs: u16,
    stop: &CancellationToken,
) -> Result<JoinSet<()>> {
    let permits = Arc::new(Semaphore::new(max_jobs.into()));
    let mut jobs = JoinSet::new();
    loop {
        // Get the permit first, so that a claimed job always starts right away.
        let permit = tokio::select! {
            biased;
            () = stop.cancelled() => return Ok(jobs),
            permit = Arc::clone(&permits).acquire_owned() => permit.context("getting permit")?,
        };
        reap(&mut jobs);

        match worker.queue.claim().await {
            Ok(Some(job)) => {
                let span = info_span!("job", id = job.id, name = %job.name, version = job.version);
                let worker = Arc::clone(worker);
                jobs.spawn(
                    async move {
                        worker.handle(&job).await;
                        drop(permit);
                    }
                    .instrument(span),
                );
                continue;
            }
            Ok(None) => {}
            Err(e) => error!("{e:#}"),
        }
        drop(permit);
        tokio::select! {
            () = stop.cancelled() => return Ok(jobs),
            () = sleep(POLL_INTERVAL) => {}
        }
    }
}

/// Remove the jobs that finished.
fn reap(jobs: &mut JoinSet<()>) {
    while let Some(finished) = jobs.try_join_next() {
        log_panic(finished);
    }
}

/// A job that panicked is retried when its lease expires.
fn log_panic(finished: Result<(), JoinError>) {
    if let Err(e) = finished {
        error!("task panicked: {e}");
    }
}

impl Worker {
    /// Run a job and store what came of it.
    async fn handle(&self, job: &Job) {
        info!(attempt = job.attempt, "started");
        let result = match timeout(self.job_timeout, self.check(job)).await {
            Ok(Ok(report)) => self.store(job, &report).await,
            Ok(Err(e)) => Err(e),
            Err(_) => Err(anyhow::anyhow!("timed out after {:?}", self.job_timeout)),
        };
        if let Err(e) = result {
            let error = format!("{e:#}");
            warn!(error, "failed");
            if let Err(e) = self.queue.fail(job, &error).await {
                error!("{e:#}");
            }
        }
    }

    async fn check(&self, job: &Job) -> Result<Report> {
        let dir = tempfile::tempdir().context("creating temporary directory")?;
        let crate_file = dir.path().join("published.crate");
        let work_dir = dir.path().join("work");
        tokio::fs::create_dir(&work_dir)
            .await
            .context("creating work directory")?;

        download::download(&self.client, job, &crate_file).await?;
        self.runner.run(&crate_file, &work_dir).await
    }

    async fn store(&self, job: &Job, report: &Report) -> Result<()> {
        if self.queue.complete(job, report).await? {
            info!(outcome = ?report.outcome, files = report.files.len(), "done");
        } else {
            warn!("took longer than its lease, dropping the result");
        }
        Ok(())
    }
}

/// The version of the cargo that the verifier will use.
async fn cargo_version() -> Result<String> {
    let output = Command::new("cargo")
        .arg("--version")
        .output()
        .await
        .context("running cargo")?;
    ensure!(output.status.success(), "cargo --version failed");
    let version = String::from_utf8(output.stdout).context("reading cargo version")?;
    Ok(version.trim().to_owned())
}

/// Canceled by Ctrl+C or SIGTERM.
struct Shutdown {
    /// First signal: don't start anything new.
    stop: CancellationToken,
    /// Second signal: don't wait for what's running either.
    quit: CancellationToken,
}

impl Shutdown {
    /// Start listening for signals, in a task of its own.
    fn listen() -> Result<Self> {
        let mut interrupt = signal(SignalKind::interrupt()).context("listening for SIGINT")?;
        let mut terminate = signal(SignalKind::terminate()).context("listening for SIGTERM")?;
        let shutdown = Self {
            stop: CancellationToken::new(),
            quit: CancellationToken::new(),
        };

        let tokens = [shutdown.stop.clone(), shutdown.quit.clone()];
        tokio::spawn(async move {
            for token in tokens {
                tokio::select! {
                    _ = interrupt.recv() => {}
                    _ = terminate.recv() => {}
                }
                token.cancel();
            }
        });
        Ok(shutdown)
    }
}
