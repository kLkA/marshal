// The id and the name of this profile. The id is made once and stays until the extension is removed or the
// person makes a new one in the options page.
const ID_BYTES = 8;

let firstInstance = null;

export async function profileInstance() {
  const { instance } = await chrome.storage.local.get("instance");
  if (instance) {
    return instance;
  }
  // Two requests at the same time must not make two ids.
  firstInstance ??= newProfileInstance();
  return firstInstance;
}

export async function newProfileInstance() {
  const bytes = crypto.getRandomValues(new Uint8Array(ID_BYTES));
  const instance = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
  await chrome.storage.local.set({ instance });
  return instance;
}

export async function profileName() {
  return (await chrome.storage.local.get("name")).name ?? "";
}

export async function setProfileName(name) {
  await chrome.storage.local.set({ name: name.trim() });
}
