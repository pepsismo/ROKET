---
trigger: always_on
description: Política de push a GitHub: solo pushear cambios grandes después de pasar una serie de pruebas de verificación completas.
---

# Reglas de Push a GitHub

## 1. Push condicionado a batería de pruebas
- **Cada cambio grande** (nuevas funcionalidades, cambios en `kernel/`, `subsystems/`, toolchains/sysroot, cargadores binarios o refactorizaciones relevantes) **solo debe pushearse a GitHub después de pasar una serie completa de pruebas** (compilación limpia + pruebas automatizadas/tests en QEMU headless correspondientes sin regresiones, panics ni timeouts).
- Mientras un cambio grande esté en desarrollo o pendiente de validación, mantener los commits en local sin hacer `git push`.
- Recién cuando toda la batería de pruebas haya pasado con evidencia verificada, ejecutar `git push` hacia el remoto (`origin`).

## 2. Higiene previa al push
- Confirmar que el árbol de trabajo esté limpio (`git status`) y que no se incluyan artefactos temporales, logs ni binarios pesados no deseados.
- En cada push de un cambio grande, reportar qué pruebas se ejecutaron y aprobaron antes de subir los commits.
