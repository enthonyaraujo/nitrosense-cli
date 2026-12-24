# NitroSense CLI

[English](README.md) · **Português do Brasil**

Controle o desempenho, as ventoinhas e outros ajustes do Acer Nitro pelo terminal do Windows. A ideia é evitar abrir a interface gráfica do NitroSense para ajustes rápidos, especialmente durante jogos, porque ela consome bastante memória RAM. Cada comando encerra assim que termina.

**Mantenha o Acer NitroSense instalado.** O CLI é um complemento não oficial e não substitui o aplicativo por completo. Ele usa o SDK incluído no NitroSense e os serviços da Acer. Para recursos que o CLI ainda não oferece, use o aplicativo original. Ao abrir, ele pode reaplicar o cenário salvo pela Acer.

## Primeiros passos

O projeto foi desenvolvido para o Acer Nitro ANV15-51 com Windows x64, NitroSense **5.2.84.0**, Windows PowerShell e Node.js 26. O adaptador verifica a versão e o conteúdo dos arquivos da Acer. Outros modelos ou atualizações do aplicativo podem ser incompatíveis.

Na pasta do projeto, execute o instalador pelo PowerShell. Ele instala o Rust GNU x64 se o Cargo estiver ausente, roda os testes e compila o executável. A primeira instalação requer internet. O único comando instalado é `%APPDATA%\npm\nitrosense.exe`. A comunicação com o SDK ainda requer `C:\Program Files\nodejs\node.exe`.

~~~powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\install.ps1
~~~

Por padrão, o instalador desativa a inicialização automática da interface da Acer e ativa a restauração de preferências ao entrar no Windows. Acrescente `-KeepStartup` para preservar a configuração atual. Abra um novo terminal e confira se o comando aponta para o executável em `npm`. Se aparecer WindowsApps primeiro, use o caminho completo do executável.

~~~powershell
Get-Command nitrosense -All
nitrosense --help
nitrosense status
nitrosense tui
~~~

## Comandos

| Comando | Função |
| --- | --- |
| `nitrosense status` | Consultar alimentação, modo e ventoinhas no serviço da Acer |
| `nitrosense hardware` | Conferir o modo diretamente no firmware pelo WMI |
| `nitrosense rpm` | Ler as rotações das ventoinhas da CPU e da GPU |
| `nitrosense profiles` | Listar cenários salvos em disco. O asterisco indica o ativo no arquivo |
| `nitrosense mode quiet` | Silencioso na tomada |
| `nitrosense mode balanced` | Equilibrado na tomada ou na bateria |
| `nitrosense mode performance` | Desempenho na tomada |
| `nitrosense mode eco` | Eco na bateria, quando disponível |
| `nitrosense fan auto` | Controle automático das ventoinhas |
| `nitrosense fan max` | Velocidade máxima das ventoinhas |
| `nitrosense fan custom 4000 5000` | Alvos aproximados de RPM da CPU e da GPU |
| `nitrosense settings` | Consultar bateria, teclado e USB |
| `nitrosense --help` | Ver comandos e exemplos |

Para automação, use `--json`, por exemplo `nitrosense status --json | ConvertFrom-Json`. O código de saída é 0 em caso de sucesso e 1 em caso de erro. Uma consulta parcial de `settings` mostra as leituras disponíveis.

## Bateria, teclado e USB

Use `on` para ativar, `off` para desativar ou omita o argumento para consultar.

| Comando | Ativado | Desativado |
| --- | --- | --- |
| `nitrosense battery-limit` | Limita a carga a 80% | Permite carga completa |
| `nitrosense backlight-timeout` | Apaga o teclado após 30 segundos de inatividade | Desativa o temporizador sem alterar o brilho |
| `nitrosense usb-charging` | Alimenta a porta USB compatível com o notebook desligado | Desativa essa alimentação |

O temporizador usa o SDK da Acer. Bateria e USB usam WMI. Se o Windows negar acesso, execute o comando específico como administrador. O CLI evita alterar a carga durante a calibração e preserva o limite de bateria da USB em 10%, 20% ou 30%. Se não reconhecer esse limite, evita a gravação.

Após uma mudança, o CLI consulta o resultado depois de cerca de 0,5 s e 3 s. Se o comando expirar, consulte o estado antes de tentar novamente.

## Painel interativo

Execute `nitrosense` ou `nitrosense tui` em um terminal com pelo menos 60 colunas e 20 linhas. Use **Tab** para alternar entre desempenho e dispositivo, **↑ ↓**, **J/K** ou os números **1–8** em desempenho e **1–6** em dispositivo para selecionar. **Enter** aplica, **R** atualiza a aba, **W** consulta o firmware e **Q** ou **Esc** sai do painel.

Ao abrir o painel, a TUI carrega as configurações em segundo plano após a primeira leitura de desempenho. **Tab** troca de aba sem aguardar as consultas. Ao voltar para uma aba, o painel reutiliza os dados de desempenho por até 3 segundos e os do dispositivo por até 30 segundos. Use **R** para atualizar antes disso. Ao pressionar **Enter**, o CLI confere o estado atual antes de aplicar a alteração.

### Ventoinhas no modo Custom

Pressione **7** para CPU ou **8** para GPU. Use **← →** para ajustar a barra selecionada em passos de 1.000 RPM. **Enter** em qualquer barra aplica os dois alvos. O painel mostra as rotações medidas no topo. Pelo terminal, use `nitrosense fan custom 4000 5000` para 4.000 RPM na CPU e 5.000 na GPU, ou `nitrosense fan custom 4000` para o mesmo alvo nas duas. Para voltar ao automático, use `nitrosense fan auto`.

A faixa de 1.000 a 8.000 RPM foi definida no CLI. As rotações possíveis dependem do equipamento. O serviço da Acer recebe porcentagens. O CLI exige leituras positivas das duas ventoinhas e faz até três ajustes, com três segundos de verificação por ajuste. Ele respeita os limites informados pela Acer e usa um piso de 30%. **Off target** indica que pelo menos uma leitura ficou a mais de 250 RPM do alvo. Mesmo nesse caso, as porcentagens confirmadas ficam aplicadas e salvas. A restauração no login reaplica essas porcentagens sem recalibrar. Não há regulação contínua. Use **R** ou `nitrosense rpm` para conferir as rotações.

## Inicialização e preferências

O controle da interface da Acer e a restauração do CLI são independentes.

| Comando | Função |
| --- | --- |
| `nitrosense startup status` | Consultar tarefas de inicialização da Acer |
| `nitrosense startup disable` | Desativar as tarefas dedicadas à abertura da interface |
| `nitrosense startup restore` | Reativar somente tarefas desativadas pelo CLI |
| `nitrosense persist save` | Salvar modo e ventilação atuais para a alimentação em uso |
| `nitrosense persist status` | Ver preferências, atalho e último resultado |
| `nitrosense persist apply` | Aplicar agora as preferências da alimentação atual |
| `nitrosense persist enable` | Ativar a restauração ao entrar no Windows |
| `nitrosense persist disable` | Remover o atalho e manter as preferências |

O CLI preserva os serviços da Acer. Tarefas compartilhadas podem afetar outras contas. Se aparecer `unverified` ou `not found`, confira o Agendador de Tarefas e os aplicativos de inicialização. Caso a interface já esteja aberta, feche-a manualmente.

Os comandos de modo e ventilação salvam cada ajuste confirmado separadamente para tomada e bateria em `%LOCALAPPDATA%\NitroSense-CLI\preferences`. O atalho **NitroSense CLI - Restore** executa uma vez ao entrar no Windows e encerra. Não há monitoramento contínuo, reaplicação ao desconectar a fonte ou restauração dos ajustes de bateria, USB e teclado. Para conferir o modo sem abrir o aplicativo, execute `nitrosense hardware`.

## Testes e remoção

Na pasta do projeto, execute `node --test --test-isolation=none test.cjs bridge.test.cjs device.test.cjs persist.test.cjs tui.test.cjs`. Os testes `.\startup.test.ps1` e `.\device.test.ps1` simulam o Agendador e o WMI. O teste da ponte requer o SDK local da Acer.

Antes de remover o CLI, use `nitrosense persist disable` e, se quiser restaurar a inicialização original, `nitrosense startup restore`. Remova apenas os arquivos do projeto em `%APPDATA%\npm`, incluindo `nitrosense-cli.install.json`. Preserve o aplicativo da Acer e o atalho em WindowsApps.
