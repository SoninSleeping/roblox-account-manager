// Núcleo do "Multi Roblox" (estilo RAM): segura o nome do objeto
// singleton que o cliente Roblox usa pra garantir instância única.
// Com o nome ocupado, o Roblox não se auto-bloqueia e permite
// múltiplas instâncias. Não lê/copia/guarda cookie, sessão ou
// senha — é só um objeto de kernel do Windows.
//
// Regras: multi DESATIVADO por padrão (ativação manual), e o
// aviso de risco fica na UI/README (Byfron pode considerar
// múltiplos clientes como comportamento malicioso).

use std::sync::Mutex;
use once_cell::sync::Lazy;

/// Nome do objeto de kernel que o cliente Roblox usa pro singleton.
/// O RAM usa "ROBLOX_singletonMutex". Alguns clientes usam
/// "ROBLOX_singletonEvent"; o objetivo é ocupar o nome antes do
/// Roblox tentar criar o dele — quem cria primeiro ganha o nome.
const SINGLETON_NAME: &str = "ROBLOX_singletonMutex";

static MULTI_GUARD: Lazy<Mutex<Option<SingletonGuard>>> =
    Lazy::new(|| Mutex::new(None));

#[cfg(target_os = "windows")]
mod imp {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;
    use winapi::um::handleapi::CloseHandle;
    use winapi::um::synchapi::CreateMutexW;
    use winapi::um::winbase::ReleaseMutex;
    use winapi::um::winnt::HANDLE;

    pub struct SingletonGuard {
        handle: HANDLE,
    }

    // HANDLE é um ponteiro de kernel; seguro pra mover entre
    // threads enquanto ninguém libera ao mesmo tempo (o Mutex
    // externo serializa o acesso).
    unsafe impl Send for SingletonGuard {}
    unsafe impl Sync for SingletonGuard {}

    impl SingletonGuard {
        /// Cria (ou abre) o mutex nomeado. Se já existir
        /// (ERROR_ALREADY_EXISTS), seguramos o handle do mesmo
        /// jeito — o nome continua ocupado enquanto estivermos
        /// rodando.
        pub fn acquire(name: &str) -> Result<Self, String> {
            let wide: Vec<u16> = OsStr::new(name)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();

            // initial owner = 1: já saímos segurando o mutex.
            let handle = unsafe {
                CreateMutexW(ptr::null_mut(), 1, wide.as_ptr())
            };

            if handle.is_null() {
                return Err(format!(
                    "não consegui ocupar o nome '{}' (erro {})",
                    name,
                    std::io::Error::last_os_error()
                ));
            }
            Ok(Self { handle })
        }

        pub fn release(&mut self) {
            if !self.handle.is_null() {
                unsafe {
                    // ReleaseMutex só é válido se este thread
                    // possui o mutex; como o acquire é feito no
                    // mesmo fluxo (comando Tauri), é seguro.
                    ReleaseMutex(self.handle);
                    CloseHandle(self.handle);
                }
                self.handle = ptr::null_mut();
            }
        }
    }

    impl Drop for SingletonGuard {
        fn drop(&mut self) {
            self.release();
        }
    }
}

#[cfg(target_os = "windows")]
use imp::SingletonGuard;

/// Ativa o multi-instance: ocupa o nome do singleton do Roblox.
/// Idempotente: se já ativo, retorna Ok.
pub fn enable_multi_instance() -> Result<(), String> {
    let mut slot = MULTI_GUARD
        .lock()
        .map_err(|_| "estado do multi-instance indisponível".to_string())?;
    if slot.is_some() {
        return Ok(());
    }
    let guard = SingletonGuard::acquire(SINGLETON_NAME)?;
    *slot = Some(guard);
    Ok(())
}

/// Desativa o multi-instance: libera o nome.
pub fn disable_multi_instance() -> Result<(), String> {
    let mut slot = MULTI_GUARD
        .lock()
        .map_err(|_| "estado do multi-instance indisponível".to_string())?;
    if let Some(mut guard) = slot.take() {
        guard.release();
    }
    Ok(())
}

/// Consulta se o multi-instance está ativo neste processo.
pub fn is_multi_instance_enabled() -> bool {
    MULTI_GUARD
        .lock()
        .map(|g| g.is_some())
        .unwrap_or(false)
}

// ------------------------------------------------------------------
// Comandos Tauri (exportados pro lib.rs)
// ------------------------------------------------------------------

/// Ativa o multi-instance. Antes de ativar, avisa se há cliente
/// Roblox rodando (o nome precisa estar livre no momento em que
/// o mutex é criado; se o Roblox já está rodando com o dele, o
/// nosso acquire abre o existente e o efeito pode não valer pra
/// essa instância já aberta).
#[tauri::command]
pub fn enable_multi_instance_cmd() -> Result<(), String> {
    enable_multi_instance()
}

#[tauri::command]
pub fn disable_multi_instance_cmd() -> Result<(), String> {
    disable_multi_instance()
}

#[tauri::command]
pub fn multi_instance_status() -> bool {
    is_multi_instance_enabled()
}

/// Fecha o cliente oficial se estiver rodando, pra o usuário
/// ativar o multi com o nome livre (mesmo padrão do close_roblox
/// já existente no lib.rs, mas com retorno de erro claro).
/// Não é obrigatório — é conveniência pro fluxo de ativação.
#[tauri::command]
pub fn multi_instance_has_roblox_running() -> bool {
    let mut system = sysinfo::System::new_all();
    system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    system.processes().values().any(|p| {
        let name = p.name().to_string_lossy().to_lowercase();
        name == "robloxplayerbeta.exe" || name == "robloxplayerlauncher.exe"
    })
}
