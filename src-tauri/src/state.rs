//! 应用全局状态。

use crate::community_loc::CommunityLocalization;
use crate::download::Net;
use crate::forge::Forge;
use crate::github::GitHub;
use crate::install_tx::Recovery;
use crate::installer::Installer;
use crate::jobs::{new_jobs, Jobs};
use crate::library::Library;
use crate::localization::Localization;
use crate::monitor::Monitor;
use crate::paths::Paths;
use crate::records::Records;
use crate::server_probe::{new_sessions, Sessions};
use std::sync::Arc;

pub struct AppState {
    pub paths: Paths,
    pub jobs: Jobs,
    pub library: Library,
    pub net: Arc<Net>,
    pub forge: Arc<Forge>,
    pub github: Arc<GitHub>,
    pub monitor: Arc<Monitor>,
    pub sessions: Sessions,
    pub localization: Arc<Localization>,
    pub community: Arc<CommunityLocalization>,
    pub installer: Arc<Installer>,
    /// 上次中途退出的安装的恢复结果
    pub recovery: Arc<Recovery>,
    pub records: Arc<Records>,
}

impl AppState {
    pub fn new(paths: Paths) -> Self {
        let library = Library::new(&paths);
        let net = Net::new();
        crate::gh_token::load(&paths, &net.github);
        Self {
            forge: Forge::new(&paths, net.clone()),
            github: GitHub::new(&paths, net.clone()),
            net,
            monitor: Monitor::new(),
            sessions: new_sessions(),
            localization: Localization::new(&paths),
            community: CommunityLocalization::new(&paths),
            installer: Installer::new(&paths),
            jobs: new_jobs(),
            recovery: Arc::default(),
            records: Arc::default(),
            library,
            paths,
        }
    }
}
