import { newProfileInstance, profileInstance, profileName, setProfileName } from "./identity.js";

const element = (id) => document.getElementById(id);

element("instance").textContent = await profileInstance();
element("new-instance").addEventListener("click", async () => {
  element("instance").textContent = await newProfileInstance();
});
element("name").value = await profileName();
element("form").addEventListener("submit", async (event) => {
  event.preventDefault();
  await setProfileName(element("name").value);
  element("saved").textContent = "Saved";
});
