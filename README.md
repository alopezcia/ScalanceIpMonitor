# 📡 Scalance Network Monitor (Windows Service)

Monitor industrial de alta disponibilidad escrito en **Rust**. Este software se ejecuta como un servicio nativo de Windows y supervisa la conectividad de estaciones remotas realizando peticiones ICMP (ping) a través de un router **Siemens Scalance** mediante túneles SSH.

---

## 🛠️ Características Principales

* **Servicio Nativo de Windows**: Gestión completa desde `services.msc` (inicio automático, recuperación tras fallos).
* **Arquitectura de Salto (SSH)**: Utiliza el CLI de un Scalance central para alcanzar subredes industriales de forma segura.
* **Lógica de Dependencia Jerárquica**: 
    * Si la **IP Pública (SIM)** no responde, el sistema marca la estación como fuera de línea y salta los pings internos.
    * Ahorra tiempo de ciclo y evita falsos positivos en redes internas.
* **Persistencia Robusta**: Motor **SQLite** integrado (bundled) para registro histórico de eventos.
* **Configuración JSON**: Ajuste de credenciales y tiempos de muestreo sin recompilar.

---

## 📂 Estructura del Proyecto

* `config.json`: Parámetros de conexión y tiempos.
* `monitoreo.db`: Base de datos con tablas `stations` (configuración) y `logs` (histórico).
* `service_events.log`: Registro de errores críticos y eventos de red.

---


## 📦 Instalación y Despliegue
### 1. Compilación
Genera el binario optimizado:
```Bash
cargo build --release
```

### 2. Preparación de la carpeta
Crea una carpeta de destino (ej: C:\Program Files\ScalanceMonitor) y copia los siguientes archivos:

* scalance_ip_service.exe (ubicado en target/release/)

* config.json

* monitoreo.db (asegúrate de que la tabla stations contenga los datos de las estaciones).

### 3. Configuración (`config.json`)
Edita el archivo con los datos de tu red:

```JSON
{
  "scalance_host": "192.168.1.1:22",
  "username": "admin",
  "password": "tu_password",
  "interval_seconds": 300
}
```

### 4. Registro como Servicio
Abre PowerShell como administrador y ejecuta:

```PowerShell
# Crear el servicio
New-Service -Name "ScalanceIpMonitor" `
            -BinaryPathName "C:\Ruta\A\Tu\Carpeta\scalance_service.exe" `
            -DisplayName "Monitor de Red Scalance" `
            -StartupType Automatic

# Iniciar
Start-Service "ScalanceIpMonitor"
```

## 📊 Estructura de la Base de Datos
El servicio utiliza dos tablas principales:

### 1. stations: Contiene la configuración de los equipos (ID, descripción, ip1, ip2, ip3, ip4).

### 2. logs: Almacena el histórico de los chequeos (ONLINE/OFFLINE).

## 📝 Logs de Eventos
Si el servicio encuentra problemas (ej: fallo de autenticación SSH o archivos faltantes), escribirá en el archivo service_events.log ubicado en la misma carpeta del ejecutable.

Notas de Mantenimiento
```
Actualización: Para actualizar el programa, detén el servicio con Stop-Service ScalanceIpMonitor, sustituye el .exe y vuelve a iniciarlo.
```

```
Base de datos: Puedes abrir monitoreo.db con cualquier visor de SQLite (como DB Browser for SQLite) para consultar el histórico de caídas o realizar reportes de disponibilidad.
```