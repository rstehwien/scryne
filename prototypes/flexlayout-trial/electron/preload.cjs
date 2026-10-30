const { contextBridge, ipcRenderer } = require("electron");

function subscribe(channel, fn) {
  const listener = (_e, ...args) => fn(...args);
  ipcRenderer.on(channel, listener);
  return () => ipcRenderer.removeListener(channel, listener);
}

contextBridge.exposeInMainWorld("scryne", {
  pty: {
    ensure: (opts) => ipcRenderer.invoke("pty:ensure", opts),
    write: (id, data) => ipcRenderer.send("pty:write", id, data),
    resize: (id, cols, rows) => ipcRenderer.send("pty:resize", id, cols, rows),
    list: () => ipcRenderer.invoke("pty:list"),
    onData: (fn) => subscribe("pty:data", fn),
    onExit: (fn) => subscribe("pty:exit", fn),
  },
  fs: {
    root: () => ipcRenderer.invoke("fs:root"),
    list: (dir) => ipcRenderer.invoke("fs:list", dir),
    read: (file) => ipcRenderer.invoke("fs:read", file),
    watch: (dir) => ipcRenderer.invoke("fs:watch", dir),
    stats: () => ipcRenderer.invoke("fs:stats"),
    resetStats: () => ipcRenderer.invoke("fs:resetStats"),
    onChanged: (fn) => subscribe("fs:changed", fn),
  },
  layout: {
    load: () => ipcRenderer.invoke("layout:load"),
    save: (json) => ipcRenderer.invoke("layout:save", json),
    clear: () => ipcRenderer.invoke("layout:clear"),
  },
});
