use std::collections::BTreeMap;
use std::fs;
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use workflow_creator::preview::{
    allocate_ephemeral_port, capture_log_watermarks, process_creation_time, read_log_deltas,
    reap_stale_lease, scrub_secret_env_vars, write_lease, AdvisoryMutex, ContainedChild,
    PreviewError,
};
use workflow_creator::schema::PreviewLease;
use workflow_creator::state::{now_ms, run_dir};

#[test]
fn secret_env_scrubbing_removes_secrets_and_preserves_runtime_vars() {
    let input = vec![
        ("PATH".to_string(), "/usr/bin".to_string()),
        ("LOCALAPPDATA".to_string(), "local".to_string()),
        ("NODE_PATH".to_string(), "node_modules".to_string()),
        ("HOME".to_string(), "home".to_string()),
        ("GEMINI_API_KEY".to_string(), "secret1".to_string()),
        ("OPENAI_API_KEY".to_string(), "secret2".to_string()),
        ("AWS_SECRET_ACCESS_KEY".to_string(), "secret3".to_string()),
        ("GITHUB_TOKEN".to_string(), "secret4".to_string()),
        ("CUSTOM_PASSWORD".to_string(), "secret5".to_string()),
    ];
    let kept: BTreeMap<String, String> = scrub_secret_env_vars(input).into_iter().collect();
    assert!(kept.contains_key("PATH"));
    assert!(kept.contains_key("LOCALAPPDATA"));
    assert!(kept.contains_key("NODE_PATH"));
    assert!(kept.contains_key("HOME"));
    assert!(!kept.contains_key("GEMINI_API_KEY"));
    assert!(!kept.contains_key("OPENAI_API_KEY"));
    assert!(!kept.contains_key("AWS_SECRET_ACCESS_KEY"));
    assert!(!kept.contains_key("GITHUB_TOKEN"));
    assert!(!kept.contains_key("CUSTOM_PASSWORD"));
}

#[test]
fn log_watermarks_read_only_new_bytes_and_reset_on_rotation(
) -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let log_file = temp.path().join("Editor.log");
    fs::write(&log_file, "old-line-1\nold-line-2\n")?;
    let globs = vec!["Editor.log".to_string(), "logs/*.log".to_string()];

    let wm = capture_log_watermarks(temp.path(), &globs)?;
    assert!(wm.contains_key("Editor.log"));

    fs::write(&log_file, "old-line-1\nold-line-2\nnew-event-ok\n")?;
    let deltas = read_log_deltas(temp.path(), &globs, &wm)?;
    let editor_delta = deltas.get("Editor.log").ok_or("missing Editor.log delta")?;
    assert_eq!(editor_delta, "new-event-ok\n");

    // Simulate rotation/truncation with shorter content.
    fs::write(&log_file, "fresh\n")?;
    let rotated = read_log_deltas(temp.path(), &globs, &wm)?;
    assert_eq!(
        rotated.get("Editor.log").map(String::as_str),
        Some("fresh\n")
    );
    Ok(())
}

#[test]
fn advisory_mutex_enforces_contention_and_reaps_stale_lock(
) -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let guard = AdvisoryMutex::acquire(temp.path(), "test-mutex", "run-a", 60)?;
    let busy = AdvisoryMutex::acquire(temp.path(), "test-mutex", "run-b", 60);
    assert!(matches!(busy, Err(PreviewError::MutexBusy { .. })));
    guard.release();

    // Write a stale lock owned by a dead PID.
    let locks_dir = temp.path().join("WorkflowCreator").join("locks");
    fs::create_dir_all(&locks_dir)?;
    fs::write(
        locks_dir.join("test-mutex.lock.json"),
        serde_json::json!({
            "mutex_name": "test-mutex",
            "run_id": "stale-run",
            "pid": 999999,
            "process_creation_time": "0",
            "acquired_at_ms": now_ms(),
            "ttl_ms": 60000
        })
        .to_string(),
    )?;
    let recovered = AdvisoryMutex::acquire(temp.path(), "test-mutex", "run-c", 60)?;
    recovered.release();
    Ok(())
}

#[test]
fn grandchild_tcp_server_is_terminated_within_2_seconds() -> Result<(), Box<dyn std::error::Error>>
{
    let temp = tempfile::tempdir()?;
    let port = allocate_ephemeral_port()?;
    let addr = SocketAddr::from(([127, 0, 0, 1], port));

    let grandchild_script = format!(
        "const net=require('net');const s=net.createServer(()=>{{}});s.listen({port},'127.0.0.1',()=>{{process.stdout.write('READY');}});setTimeout(()=>{{}},30000);"
    );
    let parent_script = format!(
        "const {{spawn}}=require('child_process');spawn(process.execPath,['-e',{}],{{stdio:'inherit'}});setTimeout(()=>{{}},30000);",
        serde_json::to_string(&grandchild_script)?
    );

    let mut contained = ContainedChild::spawn(
        "node",
        &["-e".to_string(), parent_script],
        temp.path(),
        true,
    )?;

    let wait_deadline = Instant::now() + Duration::from_secs(5);
    let mut connected = false;
    while Instant::now() < wait_deadline {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_ok() {
            connected = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(connected, "grandchild TCP server failed to start on {addr}");

    contained.terminate();

    let stop_deadline = Instant::now() + Duration::from_secs(2);
    let mut still_open = true;
    while Instant::now() < stop_deadline {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_err() {
            still_open = false;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    assert!(
        !still_open,
        "grandchild TCP server stayed open after terminate()"
    );
    Ok(())
}

#[test]
fn kill_on_cleanup_false_leaves_process_alive_and_reap_cleans_lease(
) -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let pid;
    let creation_time;
    {
        let child = ContainedChild::spawn(
            "node",
            &["-e".to_string(), "setTimeout(()=>{},15000)".to_string()],
            temp.path(),
            false,
        )?;
        pid = child.pid();
        creation_time = child
            .creation_time()
            .ok_or("missing process creation time")?;
    }

    // Drop with kill_on_cleanup: false must NOT kill the process.
    assert_eq!(
        process_creation_time(pid).as_deref(),
        Some(creation_time.as_str())
    );

    let lease = PreviewLease {
        run_id: "lease-run".to_string(),
        pid,
        process_creation_time: creation_time,
        port: 0,
        ttl_ms: 15_000,
        started_at_ms: now_ms(),
    };
    write_lease(temp.path(), &lease)?;
    let reaped = reap_stale_lease(temp.path(), "lease-run")?;
    assert!(reaped);
    assert!(!run_dir(temp.path(), "lease-run")
        .join(".preview-lease.json")
        .exists());
    Ok(())
}
