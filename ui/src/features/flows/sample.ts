export const sample = JSON.stringify(
  {
    version: "7.3",
    screens: [
      {
        id: "DETAILS",
        title: "Your details",
        terminal: false,
        layout: {
          type: "SingleColumnLayout",
          children: [
            {
              type: "Form",
              name: "details",
              children: [
                { type: "TextHeading", text: "Welcome" },
                {
                  type: "TextInput",
                  name: "name",
                  label: "Your name",
                  required: true,
                  "max-chars": 80,
                },
                {
                  type: "Footer",
                  label: "Continue",
                  "on-click-action": {
                    name: "navigate",
                    next: { type: "screen", name: "CONFIRM" },
                    payload: { name: "${form.name}" },
                  },
                },
              ],
            },
          ],
        },
      },
      {
        id: "CONFIRM",
        title: "Confirm your details",
        terminal: true,
        data: { name: { type: "string", __example__: "Ana" } },
        layout: {
          type: "SingleColumnLayout",
          children: [
            {
              type: "Form",
              name: "confirmation",
              children: [
                { type: "TextBody", text: "${data.name}" },
                {
                  type: "OptIn",
                  name: "confirmed",
                  label: "These details are correct",
                  required: true,
                },
                {
                  type: "Footer",
                  label: "Submit",
                  "on-click-action": {
                    name: "complete",
                    payload: {
                      name: "${data.name}",
                      confirmed: "${form.confirmed}",
                    },
                  },
                },
              ],
            },
          ],
        },
      },
    ],
  },
  null,
  2,
);

export const endpointSample = JSON.stringify(
  {
    version: "7.3",
    data_api_version: "3.0",
    // Meta requires a routing model for Flows powered by an endpoint.
    routing_model: { DETAILS: ["CONFIRM"], CONFIRM: [] },
    screens: [
      {
        id: "DETAILS",
        title: "Your details",
        data: { name: { type: "string", __example__: "" } },
        layout: {
          type: "SingleColumnLayout",
          children: [
            {
              type: "TextInput",
              name: "name",
              label: "Your name",
              required: true,
              "init-value": "${data.name}",
            },
            {
              type: "Footer",
              label: "Continue",
              "on-click-action": {
                name: "data_exchange",
                payload: { name: "${form.name}" },
              },
            },
          ],
        },
      },
      {
        id: "CONFIRM",
        title: "Confirm your details",
        terminal: true,
        refresh_on_back: true,
        data: {
          name: { type: "string", __example__: "Ana" },
          summary: { type: "string", __example__: "Ready to submit" },
        },
        layout: {
          type: "SingleColumnLayout",
          children: [
            { type: "TextBody", text: "${data.summary}" },
            {
              type: "Footer",
              label: "Submit",
              "on-click-action": {
                name: "data_exchange",
                payload: { name: "${data.name}" },
              },
            },
          ],
        },
      },
    ],
  },
  null,
  2,
);
