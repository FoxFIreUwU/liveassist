//! Общее состояние приложения (Arc<...>): Rust — единственный источник правды.
//! Окно и оверлей для OBS только «смотрят» на него через события (раздел 3 плана).
//! Секреты (токены, API-ключи) хранятся здесь и в `config.rs`, а не в файлах,
//! которые раздаёт локальный сервер.
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::chat::ChatService;
use crate::connections::twitch_auth::TwitchAuth;
use crate::connections::ConnData;
use crate::events::EventLog;
use crate::flows::FlowsService;
use crate::memecoins::MemecoinsService;
use crate::mixer::MixerService;
use crate::music::MusicService;
use crate::rewards_draft::DraftService;
use crate::songreq::SongreqService;
use crate::server::hub::Hub;
use crate::server::{ServerInfo, ServerRuntime};
use crate::vrwidget::VrService;

/// Быстрые переключатели окна стримера. Живут только пока программа запущена: после перезапуска
/// оверлей снова виден, а звук алертов включён (иначе после запуска в OBS мог бы быть пустой экран).
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiFlags {
    /// Оверлей скрыт: страницы в OBS ничего не рисуют.
    pub overlay_hidden: bool,
    /// Тихий режим алертов (сами алерты появятся в пункте 3.6).
    pub alerts_muted: bool,
}

pub struct AppState {
    /// Папка данных приложения (настройки и всё, что программа пишет на диск).
    pub data_dir: PathBuf,
    /// Локальный сервер для OBS и его описание для интерфейса.
    pub server: Mutex<ServerRuntime>,
    /// Шина оверлея: сцены и последние сообщения чата для страниц в OBS (раздел «Оверлей»).
    pub overlay: Arc<Hub>,
    /// Подключения (Twitch, YouTube, донаты): настройки, секреты, реальные статусы.
    pub conn: Mutex<ConnData>,
    /// Единый чат: лента сообщений, эмоуты, читатели Twitch и YouTube.
    pub chat: ChatService,
    /// Быстрые переключатели («Скрыть оверлей», «Выключить звук алертов»).
    pub ui: Mutex<UiFlags>,
    /// Журнал событий (пока — тестовый донат) и сумма донатов за сессию.
    pub events: EventLog,
    pub history: crate::history::History,
    /// Музыка из Windows: что играет сейчас, из какого приложения брать (виджет «Плеер»).
    pub music: MusicService,
    /// Микшер: громкость программ в Windows и «защита от оглушения».
    pub mixer: MixerService,
    /// Вход стримера через Twitch: токены (в памяти и в Windows Credential Manager) и ход входа.
    pub twitch_auth: TwitchAuth,
    /// Сценарии раздела «Баллы»: хранение и запуск по выкупу награды.
    pub flows: FlowsService,
    /// Черновик действий с наградами Twitch: правки копятся здесь и уходят на Twitch только после подтверждения.
    pub drafts: DraftService,
    /// Очередь заказов музыки, поступающих через выкупы наград Twitch.
    pub songreq: SongreqService,
    /// Таблица «награда Twitch → мемкоины MemeAlerts» (вкладка «Мемкоины»): правила и очередь выдач.
    pub memecoins: MemecoinsService,
    /// Виджет стримера для SteamVR: отдельный процесс (Python), его падение не трогает программу.
    pub vr: VrService,
}

pub type SharedState = Arc<AppState>;

impl AppState {
    fn lock_server(&self) -> MutexGuard<'_, ServerRuntime> {
        // Если другой поток упал с паникой, данные всё равно целы — работаем дальше.
        self.server.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn lock_conn(&self) -> MutexGuard<'_, ConnData> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn lock_ui(&self) -> MutexGuard<'_, UiFlags> {
        self.ui.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn server_info(&self) -> ServerInfo {
        self.lock_server().info.clone()
    }

    /// Останавливает все фоновые потоки программы. Безопасно вызывать несколько раз.
    pub fn shutdown(&self) {
        self.chat.stop_all();
        self.vr.shutdown();
        self.music.stop();
        // ждёт поток микшера до 0,5 с: он возвращает громкость, которую приглушил ограничитель
        self.mixer.stop();
        self.twitch_auth.shutdown();
        self.overlay.close();
        let handle = self.lock_server().handle.take();
        if let Some(mut handle) = handle {
            handle.shutdown();
        }
    }
}
