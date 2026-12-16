//! Phone lifecycle is synchronous and atomic; PINs never enter snapshots or live events.

use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize, Serializer};

use crate::automation::{AutomationPatch, ConversationalAutomation};
use crate::calling::{CallingPatch, CallingSettings};
use crate::commerce::{CommercePatch, CommerceSettings};
use crate::compliance::ComplianceInfo;
use crate::validation::ValidationError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Registration {
    Registered,
    Deregistered,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Verification {
    Verified,
    CodeRequested {
        expires_at: u64,
    },
    /// Added through `POST /{waba}/phone_numbers` and not yet verified with a code.
    Unverified,
}

/// `search_visibility` on `POST /{phone-id}`; Meta documents `VISIBLE` and `HIDDEN`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SearchVisibility {
    #[default]
    Visible,
    Hidden,
}

impl SearchVisibility {
    /// Parse Meta's documented spelling.
    ///
    /// # Errors
    /// Rejects anything other than `VISIBLE` or `HIDDEN`.
    pub fn parse(value: &str) -> Result<Self, ValidationError> {
        match value {
            "VISIBLE" => Ok(Self::Visible),
            "HIDDEN" => Ok(Self::Hidden),
            _ => Err(ValidationError(
                "search_visibility must be VISIBLE or HIDDEN.",
            )),
        }
    }
}

/// Review state of a requested display name (`new_name_status`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NameStatus {
    PendingReview,
    Approved,
    Declined,
}

/// A display name submitted with `new_display_name` and its review.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameChange {
    pub display_name: String,
    pub status: NameStatus,
}

/// Meta's display names are 2 to 75 characters.
const DISPLAY_NAME_CHARS: std::ops::RangeInclusive<usize> = 2..=75;

/// Validate a requested display name.
///
/// # Errors
/// Rejects names outside 2 to 75 characters or with control characters.
pub fn display_name(value: &str) -> Result<String, ValidationError> {
    let name = value.trim();
    if !DISPLAY_NAME_CHARS.contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(ValidationError(
            "new_display_name must contain 2 to 75 characters.",
        ));
    }
    Ok(name.into())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BusinessProfile {
    pub messaging_product: String,
    pub about: String,
    pub address: String,
    pub description: String,
    pub email: String,
    pub websites: Vec<String>,
    pub vertical: String,
    pub profile_picture_url: String,
}

impl Default for BusinessProfile {
    fn default() -> Self {
        Self {
            messaging_product: "whatsapp".into(),
            about: "WhatsApp Cloud API, locally.".into(),
            address: String::new(),
            description: String::new(),
            email: String::new(),
            websites: Vec::new(),
            vertical: "OTHER".into(),
            profile_picture_url: String::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ManagedPhone {
    registration: Registration,
    verification: Verification,
    profile: BusinessProfile,
    search_visibility: SearchVisibility,
    name_change: Option<NameChange>,
    pin: Option<SecretString>,
    conversational_automation: ConversationalAutomation,
    calling: CallingSettings,
    commerce: CommerceSettings,
    compliance: Option<ComplianceInfo>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PhoneView {
    pub phone_number_id: String,
    pub registration: Registration,
    pub verification: Verification,
    pub two_step_enabled: bool,
    pub profile: BusinessProfile,
    pub search_visibility: SearchVisibility,
    pub name_change: Option<NameChange>,
    pub conversational_automation: ConversationalAutomation,
    pub calling: CallingSettings,
}

// Persisted/public state has one serialization path; secrets cannot leak via Db serialization.
impl Serialize for ManagedPhone {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Public<'a> {
            registration: Registration,
            verification: Verification,
            two_step_enabled: bool,
            profile: &'a BusinessProfile,
            search_visibility: SearchVisibility,
            name_change: &'a Option<NameChange>,
            conversational_automation: &'a ConversationalAutomation,
            calling: &'a CallingSettings,
            commerce: CommerceSettings,
            #[serde(skip_serializing_if = "Option::is_none")]
            compliance: &'a Option<ComplianceInfo>,
        }
        Public {
            registration: self.registration,
            verification: self.verification,
            two_step_enabled: self.pin.is_some(),
            profile: &self.profile,
            search_visibility: self.search_visibility,
            name_change: &self.name_change,
            conversational_automation: &self.conversational_automation,
            calling: &self.calling,
            commerce: self.commerce,
            compliance: &self.compliance,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ManagedPhone {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Public {
            registration: Registration,
            verification: Verification,
            profile: BusinessProfile,
            // Older checkpoints predate these fields.
            #[serde(default)]
            search_visibility: SearchVisibility,
            #[serde(default)]
            name_change: Option<NameChange>,
            // Checkpoints written before conversational automation existed omit it.
            #[serde(default)]
            conversational_automation: ConversationalAutomation,
            // Checkpoints written before calling settings existed omit them.
            #[serde(default)]
            calling: CallingSettings,
            // Checkpoints written before commerce settings existed omit them.
            #[serde(default)]
            commerce: CommerceSettings,
            // Set only once business compliance information is written.
            #[serde(default)]
            compliance: Option<ComplianceInfo>,
        }
        let mut value = Public::deserialize(deserializer)?;
        // Numbers enabled before `call_permission_mode` existed get the default enabling sets.
        value.calling.default_permission_mode();
        Ok(Self {
            registration: value.registration,
            verification: value.verification,
            profile: value.profile,
            search_visibility: value.search_visibility,
            name_change: value.name_change,
            pin: None,
            conversational_automation: value.conversational_automation,
            calling: value.calling,
            commerce: value.commerce,
            compliance: value.compliance,
        })
    }
}

impl Default for ManagedPhone {
    fn default() -> Self {
        Self {
            registration: Registration::Registered,
            verification: Verification::Verified,
            profile: BusinessProfile::default(),
            search_visibility: SearchVisibility::Visible,
            name_change: None,
            pin: None,
            conversational_automation: ConversationalAutomation::default(),
            calling: CallingSettings::default(),
            commerce: CommerceSettings::default(),
            compliance: None,
        }
    }
}

impl ManagedPhone {
    /// Current registration state; mutations must use lifecycle commands.
    #[must_use]
    pub const fn registration(&self) -> Registration {
        self.registration
    }
    /// Current verification state; deadlines use caller-supplied time.
    #[must_use]
    pub const fn verification(&self) -> Verification {
        self.verification
    }
    /// Read the business profile without allowing mutations outside lifecycle commands.
    #[must_use]
    pub const fn profile(&self) -> &BusinessProfile {
        &self.profile
    }
    /// The display name last requested with `new_display_name`, if any.
    #[must_use]
    pub const fn name_change(&self) -> Option<&NameChange> {
        self.name_change.as_ref()
    }
    /// Whether the number appears in search on the messaging app.
    #[must_use]
    pub const fn search_visibility(&self) -> SearchVisibility {
        self.search_visibility
    }
    /// Read the welcome-message toggle, ice breakers, and commands.
    #[must_use]
    pub const fn conversational_automation(&self) -> &ConversationalAutomation {
        &self.conversational_automation
    }
    /// Read the Cloud API Calling settings.
    #[must_use]
    pub const fn calling(&self) -> &CallingSettings {
        &self.calling
    }
    /// Read the cart and catalog storefront settings.
    #[must_use]
    pub const fn commerce(&self) -> CommerceSettings {
        self.commerce
    }
    /// The legal entity details last written to `business_compliance_info`, if any.
    #[must_use]
    pub const fn compliance(&self) -> Option<&ComplianceInfo> {
        self.compliance.as_ref()
    }

    /// Expose the PIN only for a private checkpoint writer; never include it in diagnostics.
    #[must_use]
    pub fn persisted_pin(&self) -> Option<String> {
        self.pin.as_ref().map(|pin| pin.expose_secret().to_owned())
    }
    /// Restore a private checkpoint PIN without changing other lifecycle state.
    ///
    /// # Errors
    /// Rejects anything other than six ASCII digits.
    pub fn restore_pin(&mut self, value: &str) -> Result<(), ValidationError> {
        self.pin = Some(Pin::parse(value)?.0);
        Ok(())
    }
    /// Construct an unregistered number ready for local provisioning.
    #[must_use]
    pub fn unregistered() -> Self {
        Self {
            registration: Registration::Deregistered,
            ..Self::default()
        }
    }
    /// A number added through Graph: deregistered and not yet verified, so it must go
    /// through `request_code`, `verify_code` and `register`, as Meta's guide describes.
    #[must_use]
    pub fn unverified() -> Self {
        Self {
            verification: Verification::Unverified,
            ..Self::unregistered()
        }
    }
    /// Build a secret-free view for snapshots and live events.
    #[must_use]
    pub fn view(&self, id: &str) -> PhoneView {
        PhoneView {
            phone_number_id: id.into(),
            registration: self.registration,
            verification: self.verification,
            two_step_enabled: self.pin.is_some(),
            profile: self.profile.clone(),
            search_visibility: self.search_visibility,
            name_change: self.name_change.clone(),
            conversational_automation: self.conversational_automation.clone(),
            calling: self.calling.clone(),
        }
    }
}

#[derive(Debug)]
pub struct Pin(SecretString);
impl Pin {
    /// Validate a six-digit PIN while retaining a redacted secret value.
    ///
    /// # Errors
    /// Rejects anything other than six ASCII digits.
    pub fn parse(value: &str) -> Result<Self, ValidationError> {
        if value.len() != 6 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(ValidationError("PIN must be exactly six ASCII digits."));
        }
        Ok(Self(value.into()))
    }
}

pub enum Command {
    Register(Pin),
    Deregister,
    /// `POST /{phone-id}`: any of a PIN, a display name to review, and search visibility.
    Configure {
        pin: Option<Pin>,
        display_name: Option<String>,
        search_visibility: Option<SearchVisibility>,
    },
    /// Settle a pending display name review.
    ReviewName(NameStatus),
    RequestCode,
    VerifyCode(String),
    UpdateProfile(ProfilePatch),
    ConfigureAutomation(AutomationPatch),
    /// `POST /{phone-id}/settings` with a `calling` object.
    ConfigureCalling(CallingPatch),
    /// `POST /{phone-id}/whatsapp_commerce_settings`.
    ConfigureCommerce(CommercePatch),
    /// `POST /{phone-id}/business_compliance_info`; replaces the stored details.
    SetCompliance(Box<ComplianceInfo>),
}

impl ManagedPhone {
    /// Apply a validated phone command using caller-supplied Unix time.
    ///
    /// # Errors
    /// Rejects incorrect PINs, unverified registration, and invalid/expired verification codes.
    pub fn apply(&mut self, command: Command, now: u64) -> Result<(), ValidationError> {
        match command {
            Command::Register(pin) => {
                if self.verification != Verification::Verified {
                    return Err(ValidationError(
                        "Verify the requested code before registering.",
                    ));
                }
                if self
                    .pin
                    .as_ref()
                    .is_some_and(|current| current.expose_secret() != pin.0.expose_secret())
                {
                    return Err(ValidationError(
                        "Registration PIN does not match the configured PIN.",
                    ));
                }
                self.pin = Some(pin.0);
                self.registration = Registration::Registered;
            }
            Command::Deregister => self.registration = Registration::Deregistered,
            Command::Configure {
                pin,
                display_name,
                search_visibility,
            } => {
                if let Some(pin) = pin {
                    self.pin = Some(pin.0);
                }
                if let Some(display_name) = display_name {
                    self.name_change = Some(NameChange {
                        display_name,
                        status: NameStatus::PendingReview,
                    });
                }
                if let Some(visibility) = search_visibility {
                    self.search_visibility = visibility;
                }
            }
            Command::ReviewName(status) => {
                let change = self
                    .name_change
                    .as_mut()
                    .filter(|change| change.status == NameStatus::PendingReview)
                    .ok_or(ValidationError("No display name is waiting for review."))?;
                if status == NameStatus::PendingReview {
                    return Err(ValidationError("Approve or decline the display name."));
                }
                change.status = status;
            }
            Command::RequestCode => {
                self.verification = Verification::CodeRequested {
                    expires_at: now.saturating_add(600),
                }
            }
            Command::VerifyCode(code) => {
                if !matches!(self.verification,Verification::CodeRequested { expires_at } if now < expires_at)
                {
                    return Err(ValidationError("Request a fresh verification code first."));
                }
                if code != "123456" {
                    return Err(ValidationError("Verification code is incorrect."));
                }
                self.verification = Verification::Verified;
            }
            Command::UpdateProfile(patch) => patch.apply(&mut self.profile),
            Command::ConfigureAutomation(patch) => patch.apply(&mut self.conversational_automation),
            Command::ConfigureCalling(patch) => patch.apply(&mut self.calling),
            Command::ConfigureCommerce(patch) => patch.apply(&mut self.commerce),
            Command::SetCompliance(info) => self.compliance = Some(*info),
        }
        Ok(())
    }
}

#[derive(Default, Debug)]
pub struct ProfilePatch {
    pub about: Option<String>,
    pub address: Option<String>,
    pub description: Option<String>,
    pub email: Option<String>,
    pub websites: Option<Vec<String>>,
    pub vertical: Option<String>,
    /// Resolved by the caller from a `profile_picture_handle`.
    pub profile_picture_url: Option<String>,
}

impl ProfilePatch {
    fn apply(self, profile: &mut BusinessProfile) {
        if let Some(value) = self.about {
            profile.about = value;
        }
        if let Some(value) = self.address {
            profile.address = value;
        }
        if let Some(value) = self.description {
            profile.description = value;
        }
        if let Some(value) = self.email {
            profile.email = value;
        }
        if let Some(value) = self.websites {
            profile.websites = value;
        }
        if let Some(value) = self.vertical {
            profile.vertical = value;
        }
        if let Some(value) = self.profile_picture_url {
            profile.profile_picture_url = value;
        }
    }
}

impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Register(_) => "Register([redacted])",
            Self::Deregister => "Deregister",
            Self::Configure { .. } => "Configure([redacted])",
            Self::ReviewName(_) => "ReviewName(..)",
            Self::RequestCode => "RequestCode",
            Self::VerifyCode(_) => "VerifyCode([redacted])",
            Self::UpdateProfile(_) => "UpdateProfile(..)",
            Self::ConfigureAutomation(_) => "ConfigureAutomation(..)",
            Self::ConfigureCalling(_) => "ConfigureCalling(..)",
            Self::ConfigureCommerce(_) => "ConfigureCommerce(..)",
            Self::SetCompliance(_) => "SetCompliance(..)",
        })
    }
}
