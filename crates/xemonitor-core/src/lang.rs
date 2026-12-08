//! Detecção de idioma da UI — fonte única para GUI/cliente/diagnósticos.
//!
//! Regra (mesma em todo o projeto): `lang=` explícito na conf vence sempre;
//! sem ele, o locale do ambiente decide — qualquer locale que comece com
//! `pt` vira `pt_br`; qualquer outro vira `us` (inglês é o padrão do
//! projeto). Usado no fallback da GUI quando a chave `lang` não existe.

/// Idiomas embutidos suportados pela GUI/diagnóstico.
pub const US: &str = "us";
pub const PT_BR: &str = "pt_br";

/// Mapeia o valor de UMA variável de locale para o idioma embutido.
/// `None` = variável ausente/vazia (continua para a próxima).
fn map_locale(v: Option<&str>) -> Option<&'static str> {
    let v = v?.trim().to_ascii_lowercase();
    match v.as_str() {
        "" => None,
        "c" | "posix" => Some(US),
        s if s.starts_with("pt") => Some(PT_BR),
        _ => Some(US),
    }
}

#[cfg(windows)]
pub fn detect() -> &'static str {
    // Fase 2b (GUI Windows nativa): usar GetUserDefaultUILanguage.
    // Por ora o instalador (custom action WiX) grava `lang=` explicitamente
    // usando CultureInfo.CurrentUICulture, então este fallback raramente roda.
    US
}

#[cfg(not(windows))]
pub fn detect() -> &'static str {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Some(lang) = map_locale(std::env::var(key).ok().as_deref()) {
            return lang;
        }
    }
    US
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pt_locales_map_to_pt_br() {
        for v in ["pt_BR.UTF-8", "pt_BR", "pt-BR", "pt", "pt_PT", "PT_br"] {
            assert_eq!(map_locale(Some(v)), Some(PT_BR), "{v}");
        }
    }

    #[test]
    fn other_locales_map_to_us() {
        for v in ["en_US.UTF-8", "C.UTF-8", "C", "POSIX", "fr_FR.UTF-8", "de_DE", "ja_JP"] {
            assert_eq!(map_locale(Some(v)), Some(US), "{v}");
        }
    }

    #[test]
    fn empty_or_missing_falls_through() {
        assert_eq!(map_locale(None), None);
        assert_eq!(map_locale(Some("")), None);
        assert_eq!(map_locale(Some("   ")), None);
    }
}
