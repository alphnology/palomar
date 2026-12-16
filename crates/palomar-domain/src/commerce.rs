//! Per-number commerce settings (`whatsapp_commerce_settings`): the shopping cart and the
//! catalog storefront icon. Meta documents only client rendering for them, so they never
//! change how a catalog or product message is sent.

use serde::{Deserialize, Serialize};

/// Meta's defaults: the cart is enabled and the storefront icon is hidden.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommerceSettings {
    pub is_cart_enabled: bool,
    pub is_catalog_visible: bool,
}

impl Default for CommerceSettings {
    fn default() -> Self {
        Self {
            is_cart_enabled: true,
            is_catalog_visible: false,
        }
    }
}

/// A `POST` changes only the flags it names; naming neither changes nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CommercePatch {
    pub is_cart_enabled: Option<bool>,
    pub is_catalog_visible: Option<bool>,
}

impl CommercePatch {
    pub fn apply(self, settings: &mut CommerceSettings) {
        if let Some(value) = self.is_cart_enabled {
            settings.is_cart_enabled = value;
        }
        if let Some(value) = self.is_catalog_visible {
            settings.is_catalog_visible = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_changes_only_the_flags_it_names() {
        let mut settings = CommerceSettings::default();
        CommercePatch::default().apply(&mut settings);
        assert_eq!(settings, CommerceSettings::default());
        CommercePatch {
            is_catalog_visible: Some(true),
            ..CommercePatch::default()
        }
        .apply(&mut settings);
        assert!(settings.is_cart_enabled && settings.is_catalog_visible);
    }
}
