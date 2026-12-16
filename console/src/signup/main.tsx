import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "../styles/tokens.css";
import { RECOVERY_PATHS, RecoveryPage } from "./RecoveryPage";
import { SignupPage } from "./SignupPage";

// One bundle serves every open account page; the path the server answered decides which one.
const recovery = RECOVERY_PATHS[window.location.pathname];

const rootEl = document.getElementById("root");
if (rootEl) {
  createRoot(rootEl).render(
    <StrictMode>{recovery ? <RecoveryPage kind={recovery} /> : <SignupPage />}</StrictMode>
  );
}
