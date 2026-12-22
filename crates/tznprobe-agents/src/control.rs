use super::*;
use tznprobe_core::{
    Via,
    control::{Action, Controller},
};

#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Inspect {
    target: String,
    /// Explicit usb or wifi
    via: String,
    /// Optional proposed operation to preview without applying
    operation: Option<Action>,
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Execute {
    target: String,
    /// Explicit usb or wifi
    via: String,
    operation: Action,
}

fn open(target: &str, via: &str) -> Result<Controller> {
    ensure!(matches!(via, "usb" | "wifi"), "choose usb or wifi");
    Controller::open(target, via.parse::<Via>().map_err(anyhow::Error::msg)?)
}

impl Server {
    pub(super) async fn approve_read(
        &self,
        target: String,
        via: String,
        ctx: &RequestContext<RoleServer>,
    ) -> Result<Controller> {
        let device = tokio::task::spawn_blocking(move || open(&target, &via)).await??;
        let scope = format!(
            "{} UART{} {:?} {}",
            device.target().name,
            device.target().uart,
            device.via(),
            device.approval_binding()?
        );
        let approval = Broker::open()?;
        tokio::select! {
            _=ctx.ct.cancelled()=>anyhow::bail!("cancelled"),
            result=approval.authorize(&self.client,&scope,"inspect control","Read applied outputs, reservation and fixture settings. No control write.")=>result?,
        }
        Ok(device)
    }
    pub(super) async fn inspect(
        &self,
        p: Inspect,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Value> {
        let device = self.approve_read(p.target.clone(), p.via, &ctx).await?;
        tokio::task::spawn_blocking(move || -> Result<Value> {
            ensure!(!ctx.ct.is_cancelled(), "cancelled");
            Ok(match p.operation {
                Some(action) => json!({"preview":device.preview(action)?}),
                None => {
                    json!({"state":device.status()?,"target":p.target,"uart":device.target().uart})
                }
            })
        })
        .await?
    }

    pub(super) async fn operate(
        &self,
        p: Execute,
        ctx: RequestContext<RoleServer>,
    ) -> Result<Value> {
        let device = self.approve_read(p.target, p.via, &ctx).await?;
        let (device, preview) = tokio::task::spawn_blocking(move || -> Result<_> {
            let preview = device.preview(p.operation)?;
            Ok((device, preview))
        })
        .await??;
        let label = match preview.action {
            Action::On {} | Action::Off {} | Action::Cycle { .. } => "switch target supply",
            Action::Assert { .. } | Action::Enter {} | Action::Release {} => {
                "control recovery strap"
            }
            Action::Cancel { .. } => "cancel physical operation",
            _ => "control target buttons",
        };
        let mut reviewed = json!(preview);
        let fields = reviewed.as_object_mut().unwrap();
        fields.remove("id");
        fields.remove("previous_id");
        let hash = openssl::sha::sha256(&serde_json::to_vec(&(
            &reviewed,
            device.approval_binding()?,
        ))?);
        let scope = format!(
            "{} UART{} {}",
            preview.target,
            preview.uart,
            hash.iter().map(|b| format!("{b:02x}")).collect::<String>()
        );
        let warning = format!(
            "Physical action. Check wiring and supply. Allow permits repeats from identical output levels for one hour. Choose once for a single run.\n{reviewed}"
        );
        let approval = Broker::open()?;
        tokio::select! {
            _=ctx.ct.cancelled()=>anyhow::bail!("cancelled"),
            result=approval.authorize(&self.client,&scope,label,&warning)=>result?,
        }
        let client = self.client.clone();
        tokio::task::spawn_blocking(move || -> Result<Value> {
            match device.perform_checked(&preview, &|| ctx.ct.is_cancelled()) {
                Ok(state) => Ok(json!({"request":preview,"state":state})),
                Err(error) if !error.is::<core::control::Unknown>() => Err(error),
                Err(error) => {
                    let revoked = Broker::open().and_then(|mut b| b.revoke(&client)).is_ok();
                    anyhow::bail!(
                        "Operation {} stopped. {error}. Never replay. Grants revoked: {revoked}",
                        preview.id
                    )
                }
            }
        })
        .await?
    }
}
