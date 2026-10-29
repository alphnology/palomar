//! Phone lifecycle is synchronous and atomic; PINs never enter snapshots or live events.

use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize, Serializer};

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
    CodeRequested { expires_at: u64 },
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
    pin: Option<SecretString>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PhoneView {
    pub phone_number_id: String,
    pub registration: Registration,
    pub verification: Verification,
    pub two_step_enabled: bool,
    pub profile: BusinessProfile,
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
        }
        Public {
            registration: self.registration,
            verification: self.verification,
            two_step_enabled: self.pin.is_some(),
            profile: &self.profile,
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
        }
        let value = Public::deserialize(deserializer)?;
        Ok(Self {
            registration: value.registration,
            verification: value.verification,
            profile: value.profile,
            pin: None,
        })
    }
}

impl Default for ManagedPhone {
    fn default() -> Self {
        Self {
            registration: Registration::Registered,
            verification: Verification::Verified,
            profile: BusinessProfile::default(),
            pin: None,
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
    /// Build a secret-free view for snapshots and live events.
    #[must_use]
    pub fn view(&self, id: &str) -> PhoneView {
        PhoneView {
            phone_number_id: id.into(),
            registration: self.registration,
            verification: self.verification,
            two_step_enabled: self.pin.is_some(),
            profile: self.profile.clone(),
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
    SetPin(Pin),
    RequestCode,
    VerifyCode(String),
    UpdateProfile(ProfilePatch),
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
            Command::SetPin(pin) => self.pin = Some(pin.0),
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
    }
}

impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Register(_) => "Register([redacted])",
            Self::Deregister => "Deregister",
            Self::SetPin(_) => "SetPin([redacted])",
            Self::RequestCode => "RequestCode",
            Self::VerifyCode(_) => "VerifyCode([redacted])",
            Self::UpdateProfile(_) => "UpdateProfile(..)",
        })
    }
}
