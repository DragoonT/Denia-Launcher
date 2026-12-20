//! Launcher language (Settings > General > Language, like HoYoPlay). English is the default and
//! keeps the original wording; other languages translate the launcher's own UI text by looking the
//! English text up when it is drawn. Text that is not in the table (release notes, news, logs,
//! paths) is shown as it is.

use std::borrow::Cow;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

/// (code saved in settings.json, name shown in the dropdown in its own language).
pub const LANGS: [(&str, &str); 15] = [
    ("en", "English"),
    ("th", "ไทย"),
    ("zh", "简体中文"),
    ("zh-tw", "繁體中文"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("de", "Deutsch"),
    ("es", "Español"),
    ("fr", "Français"),
    ("id", "Indonesia"),
    ("it", "Italiano"),
    ("pt", "Português"),
    ("ru", "Русский"),
    ("tr", "Türkçe"),
    ("vi", "Tiếng Việt"),
];

static LANG: AtomicU8 = AtomicU8::new(0);

/// A known code, else "en".
pub fn normalize(code: &str) -> &'static str {
    LANGS.iter().map(|l| l.0).find(|c| *c == code.trim()).unwrap_or("en")
}

pub fn set(code: &str) {
    let code = normalize(code);
    LANG.store(LANGS.iter().position(|l| l.0 == code).unwrap_or(0) as u8, Relaxed);
}

/// Translations in LANGS order without English: [ไทย, 简体中文, 繁體中文, 日本語, 한국어, Deutsch, Español, Français,
/// Indonesia, Italiano, Português, Русский, Türkçe, Tiếng Việt]
const T: &[(&str, [&str; 14])] = &[
    ("General", ["ทั่วไป", "常规", "一般", "一般", "일반", "Allgemein", "General", "Général", "Umum", "Generale", "Geral", "Общие", "Genel", "Chung"]),
    ("Background", ["พื้นหลัง", "背景", "背景", "背景", "배경", "Hintergrund", "Fondo", "Arrière-plan", "Latar belakang", "Sfondo", "Plano de fundo", "Фон", "Arka plan", "Hình nền"]),
    ("Notifications", ["การแจ้งเตือน", "通知", "通知", "通知", "알림", "Benachrichtigungen", "Notificaciones", "Notifications", "Notifikasi", "Notifiche", "Notificações", "Уведомления", "Bildirimler", "Thông báo"]),
    ("Mods", ["ม็อด", "模组", "模組", "MOD", "모드", "Mods", "Mods", "Mods", "Mod", "Mod", "Mods", "Моды", "Modlar", "Mod"]),
    ("Log", ["บันทึก", "日志", "日誌", "ログ", "로그", "Protokoll", "Registro", "Journal", "Log", "Registro", "Registro", "Журнал", "Günlük", "Nhật ký"]),
    ("About", ["เกี่ยวกับ", "关于", "關於", "情報", "정보", "Über", "Acerca de", "À propos", "Tentang", "Informazioni", "Sobre", "О программе", "Hakkında", "Giới thiệu"]),
    ("Settings", ["การตั้งค่า", "设置", "設定", "設定", "설정", "Einstellungen", "Ajustes", "Paramètres", "Pengaturan", "Impostazioni", "Configurações", "Настройки", "Ayarlar", "Cài đặt"]),
    ("Start Game", ["เริ่มเกม", "开始游戏", "開始遊戲", "ゲーム開始", "게임 시작", "Spiel starten", "Iniciar juego", "Démarrer le jeu", "Mulai Game", "Avvia gioco", "Iniciar jogo", "Запустить игру", "Oyunu Başlat", "Bắt đầu trò chơi"]),
    ("Game Running", ["เกมกำลังทำงาน", "游戏运行中", "遊戲執行中", "ゲーム実行中", "게임 실행 중", "Spiel läuft", "Juego en ejecución", "Jeu en cours", "Game Berjalan", "Gioco in esecuzione", "Jogo em execução", "Игра запущена", "Oyun Çalışıyor", "Trò chơi đang chạy"]),
    ("Stopping…", ["กำลังหยุด…", "正在停止…", "正在停止…", "停止中…", "중지 중…", "Wird beendet…", "Deteniendo…", "Arrêt…", "Menghentikan…", "Arresto…", "Parando…", "Остановка…", "Durduruluyor…", "Đang dừng…"]),
    ("Update", ["อัปเดต", "更新", "更新", "アップデート", "업데이트", "Update", "Actualizar", "Mettre à jour", "Perbarui", "Aggiorna", "Atualizar", "Обновить", "Güncelle", "Cập nhật"]),
    ("Game Settings", ["ตั้งค่าเกม", "游戏设置", "遊戲設定", "ゲーム設定", "게임 설정", "Spieleinstellungen", "Ajustes del juego", "Paramètres du jeu", "Pengaturan Game", "Impostazioni di gioco", "Configurações do jogo", "Настройки игры", "Oyun Ayarları", "Cài đặt trò chơi"]),
    ("Add Desktop Shortcut", ["เพิ่มทางลัดบนเดสก์ท็อป", "添加桌面快捷方式", "新增桌面捷徑", "デスクトップショートカットを追加", "바탕 화면 바로 가기 추가", "Desktopverknüpfung hinzufügen", "Añadir acceso directo al escritorio", "Ajouter un raccourci sur le bureau", "Tambahkan Pintasan Desktop", "Aggiungi collegamento sul desktop", "Adicionar atalho na área de trabalho", "Добавить ярлык на рабочий стол", "Masaüstü Kısayolu Ekle", "Thêm lối tắt trên màn hình"]),
    ("Repair Now", ["ซ่อมแซมตอนนี้", "立即修复", "立即修復", "今すぐ修復", "지금 복구", "Jetzt reparieren", "Reparar ahora", "Réparer maintenant", "Perbaiki Sekarang", "Ripara ora", "Reparar agora", "Восстановить сейчас", "Şimdi Onar", "Sửa ngay"]),
    ("Close", ["ปิด", "关闭", "關閉", "閉じる", "닫기", "Schließen", "Cerrar", "Fermer", "Tutup", "Chiudi", "Fechar", "Закрыть", "Kapat", "Đóng"]),
    ("Cancel", ["ยกเลิก", "取消", "取消", "キャンセル", "취소", "Abbrechen", "Cancelar", "Annuler", "Batal", "Annulla", "Cancelar", "Отмена", "İptal", "Hủy"]),
    ("Save", ["บันทึก", "保存", "儲存", "保存", "저장", "Speichern", "Guardar", "Enregistrer", "Simpan", "Salva", "Salvar", "Сохранить", "Kaydet", "Lưu"]),
    ("Browse", ["เรียกดู", "浏览", "瀏覽", "参照", "찾아보기", "Durchsuchen", "Examinar", "Parcourir", "Telusuri", "Sfoglia", "Procurar", "Обзор", "Gözat", "Duyệt"]),
    ("Copy", ["คัดลอก", "复制", "複製", "コピー", "복사", "Kopieren", "Copiar", "Copier", "Salin", "Copia", "Copiar", "Копировать", "Kopyala", "Sao chép"]),
    ("Copied", ["คัดลอกแล้ว", "已复制", "已複製", "コピーしました", "복사됨", "Kopiert", "Copiado", "Copié", "Disalin", "Copiato", "Copiado", "Скопировано", "Kopyalandı", "Đã sao chép"]),
    ("Language", ["ภาษา", "语言", "語言", "言語", "언어", "Sprache", "Idioma", "Langue", "Bahasa", "Lingua", "Idioma", "Язык", "Dil", "Ngôn ngữ"]),
    ("Game Executable", ["ไฟล์เกม", "游戏程序", "遊戲執行檔", "ゲームの実行ファイル", "게임 실행 파일", "Spielprogramm", "Ejecutable del juego", "Exécutable du jeu", "File Game", "Eseguibile del gioco", "Executável do jogo", "Исполняемый файл игры", "Oyun Yürütülebilir Dosyası", "Tệp trò chơi"]),
    ("Open Folder", ["เปิดโฟลเดอร์", "打开文件夹", "開啟資料夾", "フォルダーを開く", "폴더 열기", "Ordner öffnen", "Abrir carpeta", "Ouvrir le dossier", "Buka Folder", "Apri cartella", "Abrir pasta", "Открыть папку", "Klasörü Aç", "Mở thư mục"]),
    ("Path to StarRail.exe", ["ตำแหน่งของ StarRail.exe", "StarRail.exe 的路径", "StarRail.exe 的路徑", "StarRail.exe のパス", "StarRail.exe 경로", "Pfad zu StarRail.exe", "Ruta de StarRail.exe", "Chemin vers StarRail.exe", "Lokasi StarRail.exe", "Percorso di StarRail.exe", "Caminho do StarRail.exe", "Путь к StarRail.exe", "StarRail.exe yolu", "Đường dẫn tới StarRail.exe"]),
    ("Game Download", ["ดาวน์โหลดเกม", "游戏下载", "遊戲下載", "ゲームのダウンロード", "게임 다운로드", "Spiel-Download", "Descarga del juego", "Téléchargement du jeu", "Unduhan Game", "Download del gioco", "Download do jogo", "Загрузка игры", "Oyun İndirme", "Tải xuống trò chơi"]),
    ("Info", ["ข้อมูล", "信息", "資訊", "情報", "정보", "Info", "Información", "Infos", "Info", "Info", "Informações", "Информация", "Bilgi", "Thông tin"]),
    ("Version:", ["เวอร์ชัน:", "版本:", "版本:", "バージョン:", "버전:", "Version:", "Versión:", "Version :", "Versi:", "Versione:", "Versão:", "Версия:", "Sürüm:", "Phiên bản:"]),
    ("Status:", ["สถานะ:", "状态:", "狀態:", "状態:", "상태:", "Status:", "Estado:", "État :", "Status:", "Stato:", "Status:", "Статус:", "Durum:", "Trạng thái:"]),
    ("Game:", ["เกม:", "游戏:", "遊戲:", "ゲーム:", "게임:", "Spiel:", "Juego:", "Jeu :", "Game:", "Gioco:", "Jogo:", "Игра:", "Oyun:", "Trò chơi:"]),
    ("Not set", ["ยังไม่ได้ตั้งค่า", "未设置", "未設定", "未設定", "설정 안 됨", "Nicht festgelegt", "Sin configurar", "Non défini", "Belum diatur", "Non impostato", "Não definido", "Не задано", "Ayarlanmadı", "Chưa đặt"]),
    ("Launcher", ["ตัวเปิดเกม", "启动器", "啟動器", "ランチャー", "런처", "Launcher", "Launcher", "Launcher", "Launcher", "Launcher", "Launcher", "Лаунчер", "Başlatıcı", "Trình khởi chạy"]),
    ("Run the launcher as administrator (like HoYoPlay)", ["เปิดตัวเปิดเกมในฐานะผู้ดูแลระบบ (เหมือน HoYoPlay)", "以管理员身份运行启动器（与 HoYoPlay 相同）", "以系統管理員身分執行啟動器（與 HoYoPlay 相同）", "ランチャーを管理者として実行 (HoYoPlay と同じ)", "런처를 관리자 권한으로 실행 (HoYoPlay와 동일)", "Launcher als Administrator ausführen (wie HoYoPlay)", "Ejecutar el launcher como administrador (como HoYoPlay)", "Exécuter le launcher en tant qu'administrateur (comme HoYoPlay)", "Jalankan launcher sebagai administrator (seperti HoYoPlay)", "Esegui il launcher come amministratore (come HoYoPlay)", "Executar o launcher como administrador (como o HoYoPlay)", "Запускать лаунчер от имени администратора (как HoYoPlay)", "Başlatıcıyı yönetici olarak çalıştır (HoYoPlay gibi)", "Chạy trình khởi chạy với quyền quản trị viên (giống HoYoPlay)"]),
    ("Run the game as administrator", ["เปิดเกมในฐานะผู้ดูแลระบบ", "以管理员身份运行游戏", "以系統管理員身分執行遊戲", "ゲームを管理者として実行", "게임을 관리자 권한으로 실행", "Spiel als Administrator ausführen", "Ejecutar el juego como administrador", "Exécuter le jeu en tant qu'administrateur", "Jalankan game sebagai administrator", "Esegui il gioco come amministratore", "Executar o jogo como administrador", "Запускать игру от имени администратора", "Oyunu yönetici olarak çalıştır", "Chạy trò chơi với quyền quản trị viên"]),
    ("Running as administrator now: Start Game opens the game without another Windows prompt.", ["ตอนนี้เปิดในฐานะผู้ดูแลระบบ: เริ่มเกมจะเปิดเกมโดยไม่มีหน้าต่างถามของ Windows อีก", "当前以管理员身份运行：开始游戏时不会再次弹出 Windows 提示。", "目前以系統管理員身分執行：開始遊戲時不會再次出現 Windows 提示。", "現在管理者として実行中: ゲーム開始時に Windows の確認は再度表示されません。", "현재 관리자 권한으로 실행 중: 게임 시작 시 Windows 확인 창이 다시 표시되지 않습니다.", "Wird jetzt als Administrator ausgeführt: Spiel starten öffnet das Spiel ohne weitere Windows-Abfrage.", "Ejecutándose como administrador: Iniciar juego abre el juego sin otro aviso de Windows.", "Exécuté en tant qu'administrateur : Démarrer le jeu ouvre le jeu sans autre invite Windows.", "Sedang berjalan sebagai administrator: Mulai Game membuka game tanpa prompt Windows lagi.", "In esecuzione come amministratore: Avvia gioco apre il gioco senza un'altra richiesta di Windows.", "Executando como administrador: Iniciar jogo abre o jogo sem outro aviso do Windows.", "Сейчас запущено от имени администратора: «Запустить игру» открывает игру без повторного запроса Windows.", "Şu anda yönetici olarak çalışıyor: Oyunu Başlat, başka bir Windows istemi olmadan oyunu açar.", "Đang chạy với quyền quản trị viên: Bắt đầu trò chơi sẽ mở trò chơi mà không hiện lại lời nhắc của Windows."]),
    ("Not running as administrator now: Windows asks once when the launcher opens; the game asks for itself until then.", ["ตอนนี้ไม่ได้เปิดในฐานะผู้ดูแลระบบ: Windows จะถามหนึ่งครั้งเมื่อเปิดตัวเปิดเกม ระหว่างนั้นเกมจะถามสิทธิ์เอง", "当前未以管理员身份运行：启动器打开时 Windows 会询问一次；在此之前游戏会自行请求权限。", "目前未以系統管理員身分執行：啟動器開啟時 Windows 會詢問一次；在此之前遊戲會自行要求權限。", "現在管理者として実行されていません: ランチャー起動時に Windows が一度確認します。それまではゲームが自分で確認します。", "현재 관리자 권한으로 실행되지 않음: 런처를 열 때 Windows가 한 번 확인합니다. 그 전까지 게임은 자체적으로 권한을 요청합니다.", "Wird jetzt nicht als Administrator ausgeführt: Windows fragt einmal beim Öffnen des Launchers; bis dahin fragt das Spiel selbst.", "No se está ejecutando como administrador: Windows pregunta una vez al abrir el launcher; hasta entonces el juego pide el permiso por su cuenta.", "Pas exécuté en tant qu'administrateur : Windows demande une fois à l'ouverture du launcher ; d'ici là, le jeu demande l'autorisation lui-même.", "Tidak berjalan sebagai administrator: Windows bertanya sekali saat launcher dibuka; sampai saat itu game meminta izin sendiri.", "Non in esecuzione come amministratore: Windows chiede una volta all'apertura del launcher; fino ad allora il gioco chiede il permesso da solo.", "Não está executando como administrador: o Windows pergunta uma vez quando o launcher abre; até lá, o jogo pede a permissão por conta própria.", "Сейчас не запущено от имени администратора: Windows спросит один раз при открытии лаунчера; до этого игра запрашивает права сама.", "Şu anda yönetici olarak çalışmıyor: Başlatıcı açıldığında Windows bir kez sorar; o zamana kadar oyun izni kendisi ister.", "Hiện không chạy với quyền quản trị viên: Windows hỏi một lần khi mở trình khởi chạy; trước đó trò chơi sẽ tự xin quyền."]),
    ("Off: the game asks for administrator rights itself each time it starts.", ["ปิด: เกมจะขอสิทธิ์ผู้ดูแลระบบเองทุกครั้งที่เริ่ม", "关闭：游戏每次启动时都会自行请求管理员权限。", "關閉：遊戲每次啟動時都會自行要求系統管理員權限。", "オフ: ゲームは起動するたびに自分で管理者権限を求めます。", "끔: 게임을 시작할 때마다 게임이 직접 관리자 권한을 요청합니다.", "Aus: Das Spiel fragt bei jedem Start selbst nach Administratorrechten.", "Desactivado: el juego pide permisos de administrador por su cuenta cada vez que se inicia.", "Désactivé : le jeu demande lui-même les droits d'administrateur à chaque démarrage.", "Mati: game meminta hak administrator sendiri setiap kali dimulai.", "Disattivato: il gioco chiede da solo i diritti di amministratore ogni volta che si avvia.", "Desligado: o jogo pede direitos de administrador por conta própria sempre que inicia.", "Выкл.: игра сама запрашивает права администратора при каждом запуске.", "Kapalı: Oyun her başladığında yönetici haklarını kendisi ister.", "Tắt: trò chơi tự xin quyền quản trị viên mỗi lần khởi động."]),
    ("None", ["ไม่มี", "无", "無", "なし", "없음", "Keine", "Ninguno", "Aucun", "Tidak ada", "Nessuna", "Nenhum", "Нет", "Yok", "Không có"]),
    ("Remove", ["ลบ", "移除", "移除", "削除", "제거", "Entfernen", "Quitar", "Retirer", "Hapus", "Rimuovi", "Remover", "Удалить", "Kaldır", "Xóa"]),
];

/// Texts with one or two values: {0} / {1}.
const F: &[(&str, [&str; 14])] = &[
    ("Downloading {0}%", ["กำลังดาวน์โหลด {0}%", "正在下载 {0}%", "正在下載 {0}%", "ダウンロード中 {0}%", "다운로드 중 {0}%", "Wird heruntergeladen {0}%", "Descargando {0}%", "Téléchargement {0} %", "Mengunduh {0}%", "Download {0}%", "Baixando {0}%", "Загрузка {0}%", "İndiriliyor {0}%", "Đang tải xuống {0}%"]),
    ("Updating {0}%", ["กำลังอัปเดต {0}%", "正在更新 {0}%", "正在更新 {0}%", "アップデート中 {0}%", "업데이트 중 {0}%", "Wird aktualisiert {0}%", "Actualizando {0}%", "Mise à jour {0} %", "Memperbarui {0}%", "Aggiornamento {0}%", "Atualizando {0}%", "Обновление {0}%", "Güncelleniyor {0}%", "Đang cập nhật {0}%"]),
];

fn is_version(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// The text in the current language (unchanged in English or when there is no translation).
pub fn tr(text: &str) -> Cow<'_, str> {
    let lang = LANG.load(Relaxed) as usize;
    if lang == 0 || text.is_empty() {
        return Cow::Borrowed(text);
    }
    let i = lang - 1;
    if let Some((_, t)) = T.iter().find(|(en, _)| *en == text) {
        return Cow::Borrowed(t[i]);
    }
    // multi-line notes: translate line by line (only the generic "- Bug fixes" line matches)
    if text.contains('\n') && text.lines().any(|l| l == "- Bug fixes" || l == "No details were written for this release.") {
        return Cow::Owned(text.split('\n').map(|l| tr(l).into_owned()).collect::<Vec<_>>().join("\n"));
    }
    for (en, t) in F {
        let parts: Vec<&str> = en.split("{0}").collect();
        let Some(rest) = text.strip_prefix(parts[0]) else { continue };
        if !parts[1].contains("{1}") {
            if let Some(v) = rest.strip_suffix(parts[1]) {
                if !v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.') {
                    return Cow::Owned(t[i].replace("{0}", v));
                }
            }
        } else if let Some((a, tail)) = rest.split_once(parts[1].split("{1}").next().unwrap()) {
            let suffix = parts[1].split("{1}").nth(1).unwrap();
            if let Some(b) = tail.strip_suffix(suffix) {
                if is_version(a) && is_version(b) {
                    return Cow::Owned(t[i].replace("{0}", a).replace("{1}", b));
                }
            }
        }
    }
    Cow::Borrowed(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_is_default_and_unchanged_and_every_language_translates() {
        set("unknown");
        assert_eq!(LANG.load(Relaxed), 0);
        assert_eq!(tr("Start Game"), "Start Game");
        assert_eq!(normalize(""), "en");
        for (code, _) in &LANGS[1..] {
            set(code);
            for (en, t) in T {
                assert_eq!(tr(en), t[LANG.load(Relaxed) as usize - 1]);
                assert!(!t.iter().any(|s| s.is_empty()));
            }
            assert_eq!(tr("some release note"), "some release note");
        }
        set("th");
        assert_eq!(tr("Downloading 5%"), "กำลังดาวน์โหลด 5%");
        set("ja");
        assert_eq!(tr("Downloading 45%"), "ダウンロード中 45%");
        set("en");
        assert_eq!(LANGS.len(), 15);
        assert_eq!(LANGS[0], ("en", "English"));
        // every HoYoPlay language, codes saved in settings.json round-trip
        let codes: Vec<&str> = LANGS.iter().map(|l| l.0).collect();
        assert_eq!(codes, ["en", "th", "zh", "zh-tw", "ja", "ko", "de", "es", "fr", "id", "it", "pt", "ru", "tr", "vi"]);
        for (code, name) in &LANGS {
            assert_eq!(normalize(code), *code);
            assert!(!name.is_empty());
        }
        for (en, t) in T.iter().chain(F) {
            assert!(!en.is_empty() && t.iter().all(|s| !s.trim().is_empty()), "{en}");
            for s in t {
                assert_eq!(s.contains("{0}"), en.contains("{0}") && !en.starts_with("- "), "{en}: {s}");
                assert_eq!(s.contains("{1}"), en.contains("{1}"), "{en}: {s}");
            }
        }
        set("zh-tw");
        assert_eq!(tr("Start Game"), "開始遊戲");
        set("de");
        assert_eq!(tr("Settings"), "Einstellungen");
        set("ru");
        assert_eq!(tr("Language"), "Язык");
        set("vi");
        assert_eq!(tr("Downloading 45%"), "Đang tải xuống 45%");
        set("tr");
        set("en");
    }
}
