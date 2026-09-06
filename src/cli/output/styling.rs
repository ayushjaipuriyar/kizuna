// Color and styling management for terminal output

use crate::cli::{CLIError, CLIResult, Color, ColorMode, TextStyle};
use std::io::{self, IsTerminal};

/// Manages color and styling for terminal output
#[derive(Clone)]
pub struct StyleManager {
    color_mode: ColorMode,
    supports_color: bool,
}

impl StyleManager {
    pub fn new(color_mode: ColorMode) -> Self {
        let supports_color = Self::detect_color_support();
        Self {
            color_mode,
            supports_color,
        }
    }

    /// Detect if terminal supports color
    fn detect_color_support() -> bool {
        // Check if stdout is a terminal
        if !io::stdout().is_terminal() {
            return false;
        }

        // Check environment variables
        if std::env::var("NO_COLOR").is_ok() {
            return false;
        }

        if let Ok(term) = std::env::var("TERM") {
            if term == "dumb" {
                return false;
            }
            if term.contains("color") || term.contains("256") {
                return true;
            }
        }

        // Check for common color-supporting terminals
        if std::env::var("COLORTERM").is_ok() {
            return true;
        }

        // Default to true on Unix-like systems
        cfg!(unix)
    }

    /// Check if colors should be used
    fn should_use_color(&self) -> bool {
        match self.color_mode {
            ColorMode::Always => true,
            ColorMode::Never => false,
            ColorMode::Auto => self.supports_color,
        }
    }

    /// Apply text styling
    pub fn apply_style(&self, text: &str, style: TextStyle) -> CLIResult<String> {
        if !self.should_use_color() {
            return Ok(text.to_string());
        }

        let mut styled = String::new();
        let mut codes = Vec::new();

        // Add style codes
        if style.bold {
            codes.push("1");
        }
        if style.italic {
            codes.push("3");
        }
        if style.underline {
            codes.push("4");
        }

        // Add color code
        if let Some(color) = style.color {
            codes.push(self.color_to_code(color));
        }

        // Apply codes if any
        if !codes.is_empty() {
            styled.push_str("\x1b[");
            styled.push_str(&codes.join(";"));
            styled.push('m');
        }

        styled.push_str(text);

        // Reset if we applied any styling
        if !codes.is_empty() {
            styled.push_str("\x1b[0m");
        }

        Ok(styled)
    }

    /// Convert color enum to ANSI code
    fn color_to_code(&self, color: Color) -> &'static str {
        match color {
            Color::Black => "30",
            Color::Red => "31",
            Color::Green => "32",
            Color::Yellow => "33",
            Color::Blue => "34",
            Color::Magenta => "35",
            Color::Cyan => "36",
            Color::White => "37",
            Color::Gray => "90",
        }
    }

    /// Create a colored string (convenience method)
    pub fn colorize(&self, text: &str, color: Color) -> CLIResult<String> {
        self.apply_style(
            text,
            TextStyle {
                color: Some(color),
                ..Default::default()
            },
        )
    }

    /// Create a bold string (convenience method)
    pub fn bold(&self, text: &str) -> CLIResult<String> {
        self.apply_style(
            text,
            TextStyle {
                bold: true,
                ..Default::default()
            },
        )
    }

    /// Create a success message (green)
    pub fn success(&self, text: &str) -> CLIResult<String> {
        self.apply_style(
            text,
            TextStyle {
                color: Some(Color::Green),
                bold: true,
                ..Default::default()
            },
        )
    }

    /// Create an error message (red)
    pub fn error(&self, text: &str) -> CLIResult<String> {
        self.apply_style(
            text,
            TextStyle {
                color: Some(Color::Red),
                bold: true,
                ..Default::default()
            },
        )
    }

    /// Create a warning message (yellow)
    pub fn warning(&self, text: &str) -> CLIResult<String> {
        self.apply_style(
            text,
            TextStyle {
                color: Some(Color::Yellow),
                bold: true,
                ..Default::default()
            },
        )
    }

    /// Create an info message (cyan)
    pub fn info(&self, text: &str) -> CLIResult<String> {
        self.apply_style(
            text,
            TextStyle {
                color: Some(Color::Cyan),
                ..Default::default()
            },
        )
    }
}

/// Color manager for managing color schemes
pub struct ColorManager {
    style_manager: StyleManager,
}

impl ColorManager {
    pub fn new(color_mode: ColorMode) -> Self {
        Self {
            style_manager: StyleManager::new(color_mode),
        }
    }

    /// Get style manager
    pub fn style_manager(&self) -> &StyleManager {
        &self.style_manager
    }

    /// Apply a color scheme to text
    pub fn apply_scheme(&self, text: &str, scheme: ColorScheme) -> CLIResult<String> {
        match scheme {
            ColorScheme::Success => self.style_manager.success(text),
            ColorScheme::Error => self.style_manager.error(text),
            ColorScheme::Warning => self.style_manager.warning(text),
            ColorScheme::Info => self.style_manager.info(text),
            ColorScheme::Default => Ok(text.to_string()),
        }
    }
}

/// Predefined color schemes
#[derive(Debug, Clone, Copy)]
pub enum ColorScheme {
    Success,
    Error,
    Warning,
    Info,
    Default,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_color_auto_detection() {
        // Auto mode respects terminal detection; we can't guarantee terminal in CI,
        // but we can verify it doesn't panic and returns consistent behavior
        let manager = StyleManager::new(ColorMode::Auto);
        let styled = manager
            .apply_style(
                "hello",
                TextStyle {
                    color: Some(Color::Red),
                    bold: true,
                    ..Default::default()
                },
            )
            .unwrap();
        // Should either be plain or styled, but must contain original text
        assert!(styled.contains("hello"));
        // If NO_COLOR is set, auto should disable colors; test with explicit env check
        // Also verify ColorManager delegates correctly
        let color_mgr = ColorManager::new(ColorMode::Auto);
        let via_scheme = color_mgr.apply_scheme("test", ColorScheme::Success).unwrap();
        assert!(via_scheme.contains("test"));
    }

    #[test]
    fn test_color_always_never() {
        // Always should produce ANSI codes regardless of terminal
        let always = StyleManager::new(ColorMode::Always);
        let styled_always = always
            .apply_style(
                "colored",
                TextStyle {
                    color: Some(Color::Cyan),
                    bold: true,
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(styled_always.contains("\x1b["));
        assert!(styled_always.contains("colored"));
        assert!(styled_always.contains("\x1b[0m"));

        // Never should produce plain text even with styling requested
        let never = StyleManager::new(ColorMode::Never);
        let styled_never = never
            .apply_style(
                "colored",
                TextStyle {
                    color: Some(Color::Cyan),
                    bold: true,
                    italic: true,
                    underline: true,
                },
            )
            .unwrap();
        assert_eq!(styled_never, "colored");
        assert!(!styled_never.contains("\x1b["));

        // ColorManager with Never should also be plain
        let cm_never = ColorManager::new(ColorMode::Never);
        let plain = cm_never.apply_scheme("warn", ColorScheme::Warning).unwrap();
        assert_eq!(plain, "warn");

        // ColorManager with Always should be styled
        let cm_always = ColorManager::new(ColorMode::Always);
        let styled = cm_always.apply_scheme("ok", ColorScheme::Success).unwrap();
        assert!(styled.contains("\x1b["));
        assert!(styled.contains("ok"));
    }

    #[test]
    fn test_no_color_mode() {
        // NO_COLOR env var should be respected indirectly via should_use_color logic
        // Directly test that Never mode ignores styling
        let manager = StyleManager::new(ColorMode::Never);
        // Test all style combinations produce plain text
        let cases = vec![
            TextStyle {
                bold: true,
                ..Default::default()
            },
            TextStyle {
                color: Some(Color::Red),
                ..Default::default()
            },
            TextStyle {
                color: Some(Color::Green),
                bold: true,
                italic: true,
                underline: true,
            },
            TextStyle::default(),
        ];
        for style in cases {
            let out = manager.apply_style("text", style).unwrap();
            assert_eq!(out, "text", "expected plain text for style {:?}", style);
        }

        // Convenience methods should also be plain in Never mode
        assert_eq!(manager.success("ok").unwrap(), "ok");
        assert_eq!(manager.error("err").unwrap(), "err");
        assert_eq!(manager.warning("warn").unwrap(), "warn");
        assert_eq!(manager.info("info").unwrap(), "info");
        assert_eq!(manager.bold("bold").unwrap(), "bold");
        assert_eq!(manager.colorize("c", Color::Blue).unwrap(), "c");

        // Check that with ColorMode::Never, color_to_code still works internally but not applied
        // Apply with no style codes should return plain too
        let plain = manager.apply_style("plain", TextStyle::default()).unwrap();
        assert_eq!(plain, "plain");
    }

    #[test]
    fn test_color_disabled() {
        let manager = StyleManager::new(ColorMode::Never);
        let styled = manager.apply_style(
            "test",
            TextStyle {
                bold: true,
                color: Some(Color::Red),
                ..Default::default()
            },
        ).unwrap();
        assert_eq!(styled, "test");
    }

    #[test]
    fn test_color_enabled() {
        let manager = StyleManager::new(ColorMode::Always);
        let styled = manager.apply_style(
            "test",
            TextStyle {
                bold: true,
                color: Some(Color::Red),
                ..Default::default()
            },
        ).unwrap();
        assert!(styled.contains("\x1b["));
        assert!(styled.contains("test"));
    }

    #[test]
    fn test_convenience_methods() {
        let manager = StyleManager::new(ColorMode::Always);
        
        let success = manager.success("ok").unwrap();
        assert!(success.contains("ok"));
        
        let error = manager.error("fail").unwrap();
        assert!(error.contains("fail"));
        
        let warning = manager.warning("warn").unwrap();
        assert!(warning.contains("warn"));
    }
}
