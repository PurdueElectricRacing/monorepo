use crate::parse_non_empty;
use std::{path, process};

#[derive(clap::Args)]
pub struct AssetArgs {
    #[arg(long, global = true)]
    pub store: Option<path::PathBuf>,

    #[command(subcommand)]
    pub command: AssetCommand,
}

#[derive(clap::Subcommand)]
pub enum AssetCommand {
    /// Create or update an asset (re-activates soft-deleted assets)
    Set {
        #[arg(long, value_parser = parse_non_empty)]
        id: String,
        #[arg(long, value_parser = parse_non_empty)]
        name: String,
        #[arg(long, default_value = "")]
        description: String,
    },
    /// List assets registered in the store
    List {
        #[arg(long)]
        include_deleted: bool,
    },
    /// Show an asset and its parameters
    Get {
        #[arg(long, value_parser = parse_non_empty)]
        id: String,
    },
    /// Soft-delete an asset
    Delete {
        #[arg(long, value_parser = parse_non_empty)]
        id: String,
    },
    /// Set or update a parameter on an asset
    SetParam {
        #[arg(long, value_parser = parse_non_empty)]
        id: String,
        #[arg(long, value_parser = parse_non_empty)]
        key: String,
        #[arg(long, allow_hyphen_values = true, value_parser = parse_finite_f64)]
        value: f64,
        #[arg(long, default_value = "")]
        unit: String,
    },
    /// Remove a parameter from an asset
    RmParam {
        #[arg(long, value_parser = parse_non_empty)]
        id: String,
        #[arg(long, value_parser = parse_non_empty)]
        key: String,
    },
}

fn parse_finite_f64(raw: &str) -> Result<f64, String> {
    let value: f64 = raw.parse().map_err(|err| format!("{err}"))?;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(format!("must be finite, got {value}"))
    }
}

pub fn run(args: &AssetArgs) -> process::ExitCode {
    let Some(store_dir) = &args.store else {
        log::error!("missing required argument --store <STORE>");
        return process::ExitCode::FAILURE;
    };

    let database = match daqstore::db::Db::open(store_dir) {
        Ok(database) => database,
        Err(err) => {
            log::error!("failed to open store ({}): {err}", store_dir.display());
            return process::ExitCode::FAILURE;
        }
    };

    let result = match &args.command {
        AssetCommand::Set {
            id,
            name,
            description,
        } => run_set(&database, id, name, description),
        AssetCommand::List { include_deleted } => run_list(&database, *include_deleted),
        AssetCommand::Get { id } => run_get(&database, id),
        AssetCommand::Delete { id } => run_delete(&database, id),
        AssetCommand::SetParam {
            id,
            key,
            value,
            unit,
        } => run_set_param(&database, id, key, *value, unit),
        AssetCommand::RmParam { id, key } => run_rm_param(&database, id, key),
    };

    match result {
        Ok(()) => process::ExitCode::SUCCESS,
        Err(err) => {
            log::error!("{err}");
            process::ExitCode::FAILURE
        }
    }
}

fn run_set(
    database: &daqstore::db::Db,
    id: &str,
    name: &str,
    description: &str,
) -> Result<(), String> {
    let now_ms = chrono::Utc::now().timestamp_millis();
    database
        .upsert_asset(&daqstore::db::models::Asset {
            asset_id: id.to_owned(),
            name: name.to_owned(),
            description: description.to_owned(),
            updated_at_ms: now_ms,
            deleted: false,
        })
        .map_err(|err| format!("failed to save asset {id:?}: {err}"))?;

    log::info!("Saved asset {id:?} ({name})");
    Ok(())
}

fn run_list(database: &daqstore::db::Db, include_deleted: bool) -> Result<(), String> {
    let assets = database
        .list_assets(include_deleted)
        .map_err(|err| format!("failed to list assets: {err}"))?;

    for asset in assets {
        let status = if asset.deleted { " [deleted]" } else { "" };
        if asset.description.is_empty() {
            println!("{}\t{}{status}", asset.asset_id, asset.name);
        } else {
            println!(
                "{}\t{}{status}\t{}",
                asset.asset_id, asset.name, asset.description
            );
        }
    }
    Ok(())
}

fn run_get(database: &daqstore::db::Db, id: &str) -> Result<(), String> {
    let asset = database
        .get_asset(id)
        .map_err(|err| format!("failed to look up asset {id:?}: {err}"))?
        .ok_or_else(|| format!("asset not found: {id:?}"))?;

    let params = database
        .list_asset_params(&asset.asset_id)
        .map_err(|err| format!("failed to load params for {id:?}: {err}"))?;

    println!("id:          {}", asset.asset_id);
    println!("name:        {}", asset.name);
    if !asset.description.is_empty() {
        println!("description: {}", asset.description);
    }
    println!("deleted:     {}", asset.deleted);
    println!("updated_ms:  {}", asset.updated_at_ms);

    if !params.is_empty() {
        println!("params:");
        for param in params {
            if param.unit.is_empty() {
                println!("  {} = {}", param.param_key, param.value);
            } else {
                println!("  {} = {} {}", param.param_key, param.value, param.unit);
            }
        }
    }
    Ok(())
}

fn run_delete(database: &daqstore::db::Db, id: &str) -> Result<(), String> {
    let now_ms = chrono::Utc::now().timestamp_millis();
    let updated = database
        .soft_delete_asset(id, now_ms)
        .map_err(|err| format!("failed to delete asset {id:?}: {err}"))?;
    if !updated {
        return Err(format!("asset not found: {id:?}"));
    }

    log::info!("Soft-deleted asset {id:?}");
    Ok(())
}

fn run_set_param(
    database: &daqstore::db::Db,
    id: &str,
    key: &str,
    value: f64,
    unit: &str,
) -> Result<(), String> {
    let asset = database
        .get_asset(id)
        .map_err(|err| format!("failed to look up asset {id:?}: {err}"))?
        .ok_or_else(|| format!("asset not found: {id:?}"))?;
    if asset.deleted {
        return Err(format!(
            "asset {id:?} is deleted; re-activate it with `daqcli asset set` first"
        ));
    }

    database
        .upsert_asset_param(&daqstore::db::models::AssetParam {
            asset_id: asset.asset_id,
            param_key: key.to_owned(),
            value,
            unit: unit.to_owned(),
        })
        .map_err(|err| format!("failed to save param {key:?} on {id:?}: {err}"))?;

    log::info!("Set {id}.{key} = {value} {unit}");
    Ok(())
}

fn run_rm_param(database: &daqstore::db::Db, id: &str, key: &str) -> Result<(), String> {
    let removed = database
        .delete_asset_param(id, key)
        .map_err(|err| format!("failed to remove param {key:?} on {id:?}: {err}"))?;
    if !removed {
        return Err(format!("parameter {key:?} not found on asset {id:?}"));
    }

    log::info!("Removed {id}.{key}");
    Ok(())
}
