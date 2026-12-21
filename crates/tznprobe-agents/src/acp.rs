use acp::{
    AcpAgent, AcpAgentConfig, Agent,
    v1::{ConnectionTo, schema::*},
};
use agent_client_protocol as acp;
use agent_client_protocol::schema::ProtocolVersion;
use anyhow::{Result, ensure};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

pub fn ask(path: PathBuf, args: Vec<String>, prompt: String) -> Result<String> {
    let program = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let agent = AcpAgent::new(AcpAgentConfig::new(path).args(args));
    let mut exe = std::env::current_exe()?;
    if exe.file_stem().is_some_and(|s| s == "tznprobe-gui") {
        exe.set_file_name(format!("tznprobe{}", std::env::consts::EXE_SUFFIX));
    }
    let cwd = tempfile::tempdir()?;
    let output = Arc::new(Mutex::new((String::new(), false)));
    let sink = output.clone();
    let client = format!("acp-{}", crate::policy::nonce()?);
    let owner = client.clone();
    let _ =
        crate::policy::Broker::open().and_then(|b| b.name(&client, &format!("{program} over ACP")));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let result = runtime.block_on(async move {
        let connection = acp::Client
            .v1()
            .on_receive_notification(
                async move |event: SessionNotification, _cx| {
                    if let SessionUpdate::AgentMessageChunk(chunk) = event.update
                        && let ContentBlock::Text(text) = chunk.content
                    {
                        let mut data = sink.lock().unwrap();
                        if !data.1 && data.0.len() + text.text.len() <= 65536 {
                            data.0.push_str(&text.text);
                        } else {
                            data.1 = true;
                        }
                    }
                    Ok(())
                },
                acp::on_receive_notification!(),
            )
            .on_receive_request(
                async move |request: RequestPermissionRequest, responder, _cx| {
                    let fields = &request.tool_call.fields;
                    let described = fields.title.as_ref().is_some_and(|s| !s.trim().is_empty())
                        || fields.raw_input.as_ref().is_some_and(|v| !v.is_null());
                    let preview = serde_json::to_string(&request.tool_call).unwrap_or_default();
                    let option = request
                        .options
                        .iter()
                        .find(|opt| opt.kind == PermissionOptionKind::AllowOnce);
                    let mut decision = RequestPermissionOutcome::Cancelled;
                    if let Some(opt) = option
                        && described
                        && !preview.is_empty()
                        && preview.len() <= 4096
                        && let Ok(b) = crate::policy::Broker::open()
                    {
                        let scope = format!("{:x?}", openssl::sha::sha256(preview.as_bytes()));
                        if b.authorize(&owner, &scope, "ACP tool", &preview)
                            .await
                            .is_ok()
                        {
                            decision = RequestPermissionOutcome::Selected(
                                SelectedPermissionOutcome::new(opt.option_id.clone()),
                            );
                        }
                    }
                    responder.respond(RequestPermissionResponse::new(decision))
                },
                acp::on_receive_request!(),
            )
            .connect_with(agent, |connection: ConnectionTo<Agent>| async move {
                connection
                    .send_request(InitializeRequest::new(ProtocolVersion::V1))
                    .block_task()
                    .await?;
                let mut session = NewSessionRequest::new(cwd.path().to_path_buf());
                if exe.is_file() {
                    let server = McpServerStdio::new("tznprobe", exe)
                        .args(vec!["agent".into(), "mcp".into()]);
                    session = session.mcp_servers(vec![McpServer::Stdio(server)]);
                }
                let id = connection
                    .send_request(session)
                    .block_task()
                    .await?
                    .session_id;
                connection
                    .send_request(PromptRequest::new(
                        id,
                        vec![ContentBlock::Text(TextContent::new(prompt))],
                    ))
                    .block_task()
                    .await?;
                Ok(())
            });
        tokio::time::timeout(Duration::from_secs(120), connection).await
    });
    crate::policy::Broker::open()?.revoke(&client)?;
    result?.map_err(|_| anyhow::anyhow!("ACP session failed, check agent configuration"))?;
    let (text, oversized) = output.lock().unwrap().clone();
    ensure!(!oversized, "ACP response exceeded 64 KiB");
    ensure!(!text.trim().is_empty(), "ACP agent returned no text");
    Ok(text)
}
