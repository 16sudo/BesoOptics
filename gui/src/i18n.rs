//! Lightweight zero-dependency localization for BesoOptics (EN, ES, PT, FR, DE, RU).
//!
//! Active language is stored in an `AtomicU8` and persisted in `%LOCALAPPDATA%\BesoOptics\settings.ini`.

use std::sync::atomic::{AtomicU8, Ordering};

static ACTIVE_LANG: AtomicU8 = AtomicU8::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En = 0,
    Es = 1,
    Pt = 2,
    Fr = 3,
    De = 4,
    Ru = 5,
}

impl Lang {
    pub const ALL: [Lang; 6] = [Lang::En, Lang::Es, Lang::Pt, Lang::Fr, Lang::De, Lang::Ru];

    pub fn label(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Es => "Español",
            Lang::Pt => "Português",
            Lang::Fr => "Français",
            Lang::De => "Deutsch",
            Lang::Ru => "Русский",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Es => "es",
            Lang::Pt => "pt",
            Lang::Fr => "fr",
            Lang::De => "de",
            Lang::Ru => "ru",
        }
    }

    pub fn from_key(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "es" => Lang::Es,
            "pt" => Lang::Pt,
            "fr" => Lang::Fr,
            "de" => Lang::De,
            "ru" => Lang::Ru,
            _ => Lang::En,
        }
    }

    fn from_u8(v: u8) -> Self {
        match v {
            1 => Lang::Es,
            2 => Lang::Pt,
            3 => Lang::Fr,
            4 => Lang::De,
            5 => Lang::Ru,
            _ => Lang::En,
        }
    }
}

#[inline]
pub fn current_lang() -> Lang {
    Lang::from_u8(ACTIVE_LANG.load(Ordering::Relaxed))
}

#[inline]
pub fn set_lang(lang: Lang) {
    ACTIVE_LANG.store(lang as u8, Ordering::Relaxed);
}

/// Translate a UI key into the currently active language (falls back to English).
pub fn tr(key: &'static str) -> &'static str {
    let l = current_lang();
    if l == Lang::En {
        return key;
    }
    match (l, key) {
        // Navigation & Footer
        (Lang::Es, "Red Dots & Holos") => "Puntos Rojos y Holos",
        (Lang::Pt, "Red Dots & Holos") => "Red Dots e Holos",
        (Lang::Fr, "Red Dots & Holos") => "Points Rouges & Holos",
        (Lang::De, "Red Dots & Holos") => "Rotpunkt & Holo",
        (Lang::Ru, "Red Dots & Holos") => "Коллиматоры",

        (Lang::Es, "Sniper & Scopes") => "Miras Telescópicas",
        (Lang::Pt, "Sniper & Scopes") => "Miras e Snipers",
        (Lang::Fr, "Sniper & Scopes") => "Lunettes & Snipers",
        (Lang::De, "Sniper & Scopes") => "Zielfernrohre",
        (Lang::Ru, "Sniper & Scopes") => "Оптические прицелы",

        (Lang::Es, "Crosshair Sandbox") => "Editor de Miras",
        (Lang::Pt, "Crosshair Sandbox") => "Editor de Mira",
        (Lang::Fr, "Crosshair Sandbox") => "Atelier Réticule",
        (Lang::De, "Crosshair Sandbox") => "Fadenkreuz-Editor",
        (Lang::Ru, "Crosshair Sandbox") => "Редактор прицела",

        (Lang::Es, "Crosshair Library") => "Biblioteca",
        (Lang::Pt, "Crosshair Library") => "Biblioteca",
        (Lang::Fr, "Crosshair Library") => "Bibliothèque",
        (Lang::De, "Crosshair Library") => "Bibliothek",
        (Lang::Ru, "Crosshair Library") => "Библиотека",

        (Lang::Es, "Save to Library") => "Guardar en Biblioteca",
        (Lang::Pt, "Save to Library") => "Salvar na Biblioteca",
        (Lang::Fr, "Save to Library") => "Enregistrer",
        (Lang::De, "Save to Library") => "In Bibliothek sichern",
        (Lang::Ru, "Save to Library") => "Сохранить в библиотеку",

        (Lang::Es, "Saved Crosshairs") => "Miras Guardadas",
        (Lang::Pt, "Saved Crosshairs") => "Miras Salvas",
        (Lang::Fr, "Saved Crosshairs") => "Réticules Enregistrés",
        (Lang::De, "Saved Crosshairs") => "Gespeicherte Absehen",
        (Lang::Ru, "Saved Crosshairs") => "Сохранённые прицелы",

        (Lang::Es, "Import Image") => "Importar Imagen",
        (Lang::Pt, "Import Image") => "Importar Imagem",
        (Lang::Fr, "Import Image") => "Importer Image",
        (Lang::De, "Import Image") => "Bild importieren",
        (Lang::Ru, "Import Image") => "Импорт PNG",

        (Lang::Es, "Load") => "Cargar",
        (Lang::Pt, "Load") => "Carregar",
        (Lang::Fr, "Load") => "Charger",
        (Lang::De, "Load") => "Laden",
        (Lang::Ru, "Load") => "Открыть",

        (Lang::Es, "Delete") => "Borrar",
        (Lang::Pt, "Delete") => "Excluir",
        (Lang::Fr, "Delete") => "Supprimer",
        (Lang::De, "Delete") => "Löschen",
        (Lang::Ru, "Delete") => "Удалить",

        (Lang::Es, "Crosshairs") => "Miras",
        (Lang::Pt, "Crosshairs") => "Miras",
        (Lang::Fr, "Crosshairs") => "Réticules",
        (Lang::De, "Crosshairs") => "Fadenkreuze",
        (Lang::Ru, "Crosshairs") => "Прицелы",

        (Lang::Es, "Designer") => "Diseñador",
        (Lang::Pt, "Designer") => "Designer",
        (Lang::Fr, "Designer") => "Créateur",
        (Lang::De, "Designer") => "Designer",
        (Lang::Ru, "Designer") => "Дизайнер",

        (Lang::Es, "Featured") => "Destacados",
        (Lang::Pt, "Featured") => "Destaques",
        (Lang::Fr, "Featured") => "En vedette",
        (Lang::De, "Featured") => "Empfohlen",
        (Lang::Ru, "Featured") => "Популярные",

        (Lang::Es, "Saved") => "Guardados",
        (Lang::Pt, "Saved") => "Salvos",
        (Lang::Fr, "Saved") => "Enregistrés",
        (Lang::De, "Saved") => "Gespeichert",
        (Lang::Ru, "Saved") => "Сохранённые",

        (Lang::Es, "Scopes") => "Miras 3D",
        (Lang::Pt, "Scopes") => "Lunetas 3D",
        (Lang::Fr, "Scopes") => "Lunettes 3D",
        (Lang::De, "Scopes") => "Zielfernrohre",
        (Lang::Ru, "Scopes") => "Оптика 3D",

        (Lang::Es, "Settings & Help") => "Ajustes y Ayuda",
        (Lang::Pt, "Settings & Help") => "Ajustes e Ajuda",
        (Lang::Fr, "Settings & Help") => "Paramètres & Aide",
        (Lang::De, "Settings & Help") => "Einstellungen & Hilfe",
        (Lang::Ru, "Settings & Help") => "Настройки и помощь",

        (Lang::Es, "Reset to Default") => "Restablecer",
        (Lang::Pt, "Reset to Default") => "Restaurar Padrão",
        (Lang::Fr, "Reset to Default") => "Réinitialiser",
        (Lang::De, "Reset to Default") => "Zurücksetzen",
        (Lang::Ru, "Reset to Default") => "Сбросить",

        (Lang::Es, "Export .dgtex") => "Exportar .dgtex",
        (Lang::Pt, "Export .dgtex") => "Exportar .dgtex",
        (Lang::Fr, "Export .dgtex") => "Exporter .dgtex",
        (Lang::De, "Export .dgtex") => "Export .dgtex",
        (Lang::Ru, "Export .dgtex") => "Экспорт .dgtex",

        (Lang::Es, "Applying…") => "Aplicando…",
        (Lang::Pt, "Applying…") => "Aplicando…",
        (Lang::Fr, "Applying…") => "Application…",
        (Lang::De, "Applying…") => "Anwenden…",
        (Lang::Ru, "Applying…") => "Применение…",

        (Lang::Es, "Apply to All Scopes") => "Aplicar a Miras",
        (Lang::Pt, "Apply to All Scopes") => "Aplicar às Miras",
        (Lang::Fr, "Apply to All Scopes") => "Appliquer aux Lunettes",
        (Lang::De, "Apply to All Scopes") => "Auf alle Scopes",
        (Lang::Ru, "Apply to All Scopes") => "На все прицелы",

        (Lang::Es, "Apply to All Red Dots") => "Aplicar a Todos",
        (Lang::Pt, "Apply to All Red Dots") => "Aplicar a Todos",
        (Lang::Fr, "Apply to All Red Dots") => "Appliquer à Tous",
        (Lang::De, "Apply to All Red Dots") => "Auf alle Rotpunkte",
        (Lang::Ru, "Apply to All Red Dots") => "На все коллиматоры",

        (Lang::Es, "Apply 6-Shape Pack") => "Aplicar Pack 6",
        (Lang::Pt, "Apply 6-Shape Pack") => "Aplicar Pack 6",
        (Lang::Fr, "Apply 6-Shape Pack") => "Appliquer Pack 6",
        (Lang::De, "Apply 6-Shape Pack") => "6er-Pack anwenden",
        (Lang::Ru, "Apply 6-Shape Pack") => "Набор 6 форм",

        (Lang::Es, "Apply Selected Sights") => "Aplicar Elegidos",
        (Lang::Pt, "Apply Selected Sights") => "Aplicar Escolhidos",
        (Lang::Fr, "Apply Selected Sights") => "Appliquer Sélection",
        (Lang::De, "Apply Selected Sights") => "Auswahl anwenden",
        (Lang::Ru, "Apply Selected Sights") => "На выбранные",

        (Lang::Es, "Apply to Red Dots") => "Aplicar a Holos",
        (Lang::Pt, "Apply to Red Dots") => "Aplicar aos Holos",
        (Lang::Fr, "Apply to Red Dots") => "Appliquer aux Holos",
        (Lang::De, "Apply to Red Dots") => "Auf Rotpunkte",
        (Lang::Ru, "Apply to Red Dots") => "На коллиматоры",

        (Lang::Es, "Apply to All Optics") => "Aplicar a Todo",
        (Lang::Pt, "Apply to All Optics") => "Aplicar a Tudo",
        (Lang::Fr, "Apply to All Optics") => "Appliquer à Tout",
        (Lang::De, "Apply to All Optics") => "Auf alle Optiken",
        (Lang::Ru, "Apply to All Optics") => "На всю оптику",

        // Viewport & Backdrops
        (Lang::Es, "Preview Sight") => "Vista Previa",
        (Lang::Pt, "Preview Sight") => "Prévia",
        (Lang::Fr, "Preview Sight") => "Aperçu",
        (Lang::De, "Preview Sight") => "Vorschau",
        (Lang::Ru, "Preview Sight") => "Просмотр",

        (Lang::Es, "Range Bay") => "Galería",
        (Lang::Pt, "Range Bay") => "Estande",
        (Lang::Fr, "Range Bay") => "Stand de Tir",
        (Lang::De, "Range Bay") => "Schießstand",
        (Lang::Ru, "Range Bay") => "Тир",

        (Lang::Es, "Vice Beach") => "Playa Vice",
        (Lang::Pt, "Vice Beach") => "Praia Vice",
        (Lang::Fr, "Vice Beach") => "Vice Beach",
        (Lang::De, "Vice Beach") => "Vice Beach",
        (Lang::Ru, "Vice Beach") => "Пляж",

        (Lang::Es, "Leonida Sunset") => "Atardecer",
        (Lang::Pt, "Leonida Sunset") => "Pôr do Sol",
        (Lang::Fr, "Leonida Sunset") => "Coucher",
        (Lang::De, "Leonida Sunset") => "Abendrot",
        (Lang::Ru, "Leonida Sunset") => "Закат",

        (Lang::Es, "Night Street") => "Noche",
        (Lang::Pt, "Night Street") => "Noite",
        (Lang::Fr, "Night Street") => "Nuit",
        (Lang::De, "Night Street") => "Nacht",
        (Lang::Ru, "Night Street") => "Ночь",

        // Inspector cards & common labels
        (Lang::Es, "Choose Reticle") => "Elegir Retícula",
        (Lang::Pt, "Choose Reticle") => "Escolher Retícula",
        (Lang::Fr, "Choose Reticle") => "Choisir Réticule",
        (Lang::De, "Choose Reticle") => "Absehen wählen",
        (Lang::Ru, "Choose Reticle") => "Выбор сетки",

        (Lang::Es, "Apply To") => "Aplicar en",
        (Lang::Pt, "Apply To") => "Aplicar em",
        (Lang::Fr, "Apply To") => "Appliquer sur",
        (Lang::De, "Apply To") => "Anwenden auf",
        (Lang::Ru, "Apply To") => "Применить к",

        (Lang::Es, "All Red Dots") => "Todos",
        (Lang::Pt, "All Red Dots") => "Todos",
        (Lang::Fr, "All Red Dots") => "Tous",
        (Lang::De, "All Red Dots") => "Alle",
        (Lang::Ru, "All Red Dots") => "Все прицелы",

        (Lang::Es, "Choose Sights") => "Elegir Miras",
        (Lang::Pt, "Choose Sights") => "Escolher Miras",
        (Lang::Fr, "Choose Sights") => "Choisir Viseurs",
        (Lang::De, "Choose Sights") => "Auswählen",
        (Lang::Ru, "Choose Sights") => "Выбрать",

        (Lang::Es, "Size & Color") => "Tamaño y Color",
        (Lang::Pt, "Size & Color") => "Tamanho e Cor",
        (Lang::Fr, "Size & Color") => "Taille & Couleur",
        (Lang::De, "Size & Color") => "Größe & Farbe",
        (Lang::Ru, "Size & Color") => "Размер и цвет",

        (Lang::Es, "Size Inside Sight") => "Tamaño en la Mira",
        (Lang::Pt, "Size Inside Sight") => "Tamanho na Mira",
        (Lang::Fr, "Size Inside Sight") => "Taille dans le Viseur",
        (Lang::De, "Size Inside Sight") => "Größe im Visier",
        (Lang::Ru, "Size Inside Sight") => "Размер в прицеле",

        (Lang::Es, "Color") => "Color",
        (Lang::Pt, "Color") => "Cor",
        (Lang::Fr, "Color") => "Couleur",
        (Lang::De, "Color") => "Farbe",
        (Lang::Ru, "Color") => "Цвет",

        (Lang::Es, "Glow Brightness") => "Brillo",
        (Lang::Pt, "Glow Brightness") => "Brilho",
        (Lang::Fr, "Glow Brightness") => "Luminosité",
        (Lang::De, "Glow Brightness") => "Helligkeit",
        (Lang::Ru, "Glow Brightness") => "Яркость",

        (Lang::Es, "Bright Center Core") => "Centro Brillante",
        (Lang::Pt, "Bright Center Core") => "Centro Brilhante",
        (Lang::Fr, "Bright Center Core") => "Centre Lumineux",
        (Lang::De, "Bright Center Core") => "Heller Kern",
        (Lang::Ru, "Bright Center Core") => "Яркий центр",

        (Lang::Es, "Shape Details") => "Detalles de Forma",
        (Lang::Pt, "Shape Details") => "Detalhes da Forma",
        (Lang::Fr, "Shape Details") => "Détails de Forme",
        (Lang::De, "Shape Details") => "Form-Details",
        (Lang::Ru, "Shape Details") => "Параметры формы",

        (Lang::Es, "Choose Scope Reticle") => "Retícula de Mira",
        (Lang::Pt, "Choose Scope Reticle") => "Retícula da Mira",
        (Lang::Fr, "Choose Scope Reticle") => "Réticule de Lunette",
        (Lang::De, "Choose Scope Reticle") => "Zielfernrohr-Absehen",
        (Lang::Ru, "Choose Scope Reticle") => "Сетка прицела",

        (Lang::Es, "Customize Reticle") => "Personalizar Retícula",
        (Lang::Pt, "Customize Reticle") => "Personalizar Retícula",
        (Lang::Fr, "Customize Reticle") => "Personnaliser",
        (Lang::De, "Customize Reticle") => "Absehen anpassen",
        (Lang::Ru, "Customize Reticle") => "Настройка сетки",

        (Lang::Es, "Scope Extras") => "Extras de Mira",
        (Lang::Pt, "Scope Extras") => "Extras da Mira",
        (Lang::Fr, "Scope Extras") => "Options Lunette",
        (Lang::De, "Scope Extras") => "Scope-Extras",
        (Lang::Ru, "Scope Extras") => "Дополнительно",

        (Lang::Es, "Clear Lens Glass") => "Cristal Limpio",
        (Lang::Pt, "Clear Lens Glass") => "Lente Limpa",
        (Lang::Fr, "Clear Lens Glass") => "Verre Clair",
        (Lang::De, "Clear Lens Glass") => "Klares Glas",
        (Lang::Ru, "Clear Lens Glass") => "Чистые линзы",

        (Lang::Es, "Real-Brand Markings") => "Marcas Reales",
        (Lang::Pt, "Real-Brand Markings") => "Marcas Reais",
        (Lang::Fr, "Real-Brand Markings") => "Marquages Réels",
        (Lang::De, "Real-Brand Markings") => "Echte Marken",
        (Lang::Ru, "Real-Brand Markings") => "Реальные бренды",

        (Lang::Es, "Game Folder") => "Carpeta del Juego",
        (Lang::Pt, "Game Folder") => "Pasta do Jogo",
        (Lang::Fr, "Game Folder") => "Dossier du Jeu",
        (Lang::De, "Game Folder") => "Spielordner",
        (Lang::Ru, "Game Folder") => "Папка игры",

        (Lang::Es, "Browse") => "Buscar",
        (Lang::Pt, "Browse") => "Procurar",
        (Lang::Fr, "Browse") => "Parcourir",
        (Lang::De, "Browse") => "Ordner",
        (Lang::Ru, "Browse") => "Обзор",

        (Lang::Es, "Language") => "Idioma",
        (Lang::Pt, "Language") => "Idioma",
        (Lang::Fr, "Language") => "Langue",
        (Lang::De, "Language") => "Sprache",
        (Lang::Ru, "Language") => "Язык",

        (Lang::Es, "Theme & Appearance") => "Tema y Apariencia",
        (Lang::Pt, "Theme & Appearance") => "Tema e Aparência",
        (Lang::Fr, "Theme & Appearance") => "Thème & Apparence",
        (Lang::De, "Theme & Appearance") => "Design & Thema",
        (Lang::Ru, "Theme & Appearance") => "Тема и внешний вид",

        (Lang::Es, "Viewport Preferences") => "Preferencias 3D",
        (Lang::Pt, "Viewport Preferences") => "Preferências 3D",
        (Lang::Fr, "Viewport Preferences") => "Préférences 3D",
        (Lang::De, "Viewport Preferences") => "3D-Einstellungen",
        (Lang::Ru, "Viewport Preferences") => "Настройки 3D",

        (Lang::Es, "Troubleshooting & Health Check") => "Diagnóstico y Ayuda",
        (Lang::Pt, "Troubleshooting & Health Check") => "Diagnóstico e Ajuda",
        (Lang::Fr, "Troubleshooting & Health Check") => "Diagnostic & Aide",
        (Lang::De, "Troubleshooting & Health Check") => "Diagnose & Hilfe",
        (Lang::Ru, "Troubleshooting & Health Check") => "Диагностика и помощь",

        (Lang::Es, "Updates") => "Actualizaciones",
        (Lang::Pt, "Updates") => "Atualizações",
        (Lang::Fr, "Updates") => "Mises à jour",
        (Lang::De, "Updates") => "Updates",
        (Lang::Ru, "Updates") => "Обновления",

        (Lang::Es, "Back to Optic Studio") => "Volver al Estudio",
        (Lang::Pt, "Back to Optic Studio") => "Voltar ao Estúdio",
        (Lang::Fr, "Back to Optic Studio") => "Retour au Studio",
        (Lang::De, "Back to Optic Studio") => "Zurück zum Studio",
        (Lang::Ru, "Back to Optic Studio") => "Назад в студию",

        (Lang::Es, "Default") => "Original",
        (Lang::Pt, "Default") => "Padrão",
        (Lang::Fr, "Default") => "Défaut",
        (Lang::De, "Default") => "Standard",
        (Lang::Ru, "Default") => "Стандарт",

        _ => key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_languages_roundtrip_and_translate_core_keys() {
        let prev = current_lang();
        for lang in Lang::ALL {
            assert_eq!(Lang::from_key(lang.key()), lang);
            set_lang(lang);
            assert!(!tr("Red Dots & Holos").is_empty());
            assert!(!tr("Reset to Default").is_empty());
            assert!(!tr("Game Folder").is_empty());
            if lang != Lang::En {
                assert_ne!(tr("Game Folder"), "Game Folder");
            }
        }
        set_lang(prev);
    }
}
