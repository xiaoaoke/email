import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import NotifyPopup from "./components/NotifyPopup";
import "./index.css";

const isNotifyPopup =
  new URLSearchParams(window.location.search).get("mode") === "notify";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {isNotifyPopup ? <NotifyPopup /> : <App />}
  </React.StrictMode>
);
