// Synthetic inputs shared by fixture generation and the real-client runner.
export const PHONE = "1000000000000201";
export const WABA = "1000000000000101";
export const USER = "15551230001";
export const TOKEN = "palomar-compatibility-only";
export const CASES = [
  {
    name: "text",
    args: ["send", "text", USER, "Hello from Paloma", "--preview-url"],
  },
  {
    name: "location",
    args: [
      "send",
      "location",
      USER,
      "--lat",
      "18.4861",
      "--long",
      "-69.9312",
      "--name",
      "Santo Domingo",
    ],
  },
  { name: "number-get", args: ["number", "get"] },
  { name: "number-list", args: ["number", "list"] },
  { name: "profile-get", args: ["profile", "get"] },
  {
    name: "template-create",
    args: [
      "template",
      "create",
      "--name",
      "compat_hello",
      "--category",
      "UTILITY",
      "--language",
      "en_US",
      "--body",
      "Hi {{1}}",
      "--example",
      "Ana",
    ],
  },
  {
    name: "template-send",
    args: [
      "send",
      "template",
      USER,
      "compat_hello",
      "--lang",
      "en_US",
      "--body-var",
      "Ana",
      // Skip Paloma's category lookup so the dry run is one concrete request.
      "--via",
      "cloud",
    ],
  },
  { name: "media-get", args: ["media", "get", "media-placeholder"] },
  {
    name: "image-send",
    args: [
      "send",
      "image",
      USER,
      "--id",
      "media-placeholder",
      "--caption",
      "From Paloma",
    ],
  },
];
