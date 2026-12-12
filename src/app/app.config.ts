import { ApplicationConfig, provideBrowserGlobalErrorListeners } from "@angular/core";
import { provideRouter, withComponentInputBinding, withHashLocation } from "@angular/router";
import { provideTauriAppInfo, provideTauriUpdater } from "@gravionlabs/helix-tauri";
import { provideHxTheme } from "@gravionlabs/helix-ui";
import { routes } from "./app.routes";
import { IPC_FACTORY } from "./core/ipc";
import { Ipc } from "./core/ipc";

export const appConfig: ApplicationConfig = {
  providers: [
    provideBrowserGlobalErrorListeners(),
    provideRouter(routes, withHashLocation(), withComponentInputBinding()),
    provideHxTheme(),
    { provide: Ipc, useFactory: IPC_FACTORY },
    // HxUpdateService checks and installs through tauri-plugin-helix; outside Tauri it never finds an update.
    // Nothing calls HxUpdateService.start(): the only network call happens when the user asks for it.
    provideTauriUpdater(),
    // Reads the version and the channel before the first render; outside Tauri the version is empty.
    provideTauriAppInfo(),
  ],
};
