# NitroSense CLI

[English](README.md) · **Português do Brasil**

Controle modos de desempenho, ventoinhas, bateria, teclado e USB pelo terminal do Windows. A ideia é evitar abrir a interface gráfica do NitroSense e poupar memória durante os jogos.

**Mantenha o Acer NitroSense instalado.** Este complemento não oficial usa o SDK e os serviços da Acer. Ele não substitui o aplicativo completo. Abrir o aplicativo pode reaplicar o cenário salvo.

## Requisitos e instalação

- Windows x64 · Acer Nitro ANV15-51 · NitroSense **5.2.84.0**
- Windows PowerShell · Node.js 26 (`C:\Program Files\nodejs\node.exe`)
- O adaptador verifica a versão e os arquivos do SDK. Atualizações do aplicativo podem impedir a conexão.

Abra `NitroSense-CLI-Setup.exe`. Escolha **1** ou pressione **Enter** para inglês ou escolha **2** para português do Brasil. O instalador salva esse idioma para o painel. Pressione **L** em qualquer aba para trocar o idioma e salvar a preferência. Se o CLI já estiver instalado, feche o painel e abra o instalador novamente. Escolha **1** para atualizar mantendo a inicialização atual, **2** para remover ou **0** para cancelar. Confirme a remoção com **S** em português ou **Y** em inglês. O instalador remove o CLI e seus atalhos, restaura as tarefas da Acer desativadas pelo CLI e preserva as preferências salvas.

Se estiver usando o executável avulso, abra o PowerShell na pasta dele e execute

~~~powershell
.\nitrosense.exe --help
.\nitrosense.exe status
.\nitrosense.exe tui
~~~

Para compilar e instalar a partir do código-fonte, execute na raiz do projeto

~~~powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\install.ps1 -DesktopShortcut -KeepStartup
~~~

O instalador prepara o Rust se necessário, executa os testes e instala o binário em `%APPDATA%\npm`.

- `-DesktopShortcut` cria o atalho **NitroSense CLI** na área de trabalho para abrir o painel. Omita para não criar o atalho.
- `-KeepStartup` preserva a inicialização atual. Sem essa opção, o instalador desativa as tarefas de abertura da interface Acer e ativa a restauração de preferências no login.
- `-BuildSetup` gera e testa `dist\NitroSense-CLI-Setup.exe` em um perfil temporário.

Em um novo terminal, use `Get-Command nitrosense -All` para conferir o caminho. Se o alias da Acer aparecer primeiro, use `& "$env:APPDATA\npm\nitrosense.exe" tui`.

## Painel interativo

![Desempenho e ventoinhas](docs/performance.png)

Use **Tab** para trocar de aba, **↑ ↓** ou **J/K** para selecionar e **Enter** para aplicar. **R** atualiza, **W** consulta o firmware na aba de desempenho e **Q** ou **Esc** sai. Tamanho mínimo de 60 colunas por 20 linhas.

Em **Custom**, escolha **7** para CPU ou **8** para GPU. Use **← →** em passos de 1.000 RPM. **Enter** aplica os dois alvos.

Os alvos de 1.000 a 8.000 RPM são aproximados. A Acer recebe porcentagens. O CLI precisa de duas leituras positivas, usa um piso de 30% e faz até três ajustes. **Off target** indica diferença superior a 250 RPM em uma das ventoinhas. As porcentagens confirmadas ficam aplicadas e salvas mesmo nesse caso. Não há regulação contínua.

![Bateria, teclado e USB](docs/device.png)

As opções controlam o limite de carga de 80%, o desligamento da luz do teclado após 30 segundos e a alimentação USB com o notebook desligado. Se o WMI negar acesso, tente o comando em um terminal como administrador.

## Comandos

~~~text
nitrosense tui
nitrosense status
nitrosense hardware
nitrosense rpm
nitrosense profiles
nitrosense settings
nitrosense mode quiet|balanced|performance|eco
nitrosense fan auto|max
nitrosense fan custom 4000 5000
nitrosense battery-limit [on|off]
nitrosense backlight-timeout [on|off]
nitrosense usb-charging [on|off]
nitrosense startup status|disable|restore
nitrosense persist status|enable|disable|save|apply
nitrosense status --json
nitrosense --help
nitrosense --version
~~~

Escolha uma alternativa por vez. Omita o valor das opções de dispositivo para consultar. Use quiet ou performance na tomada e eco na bateria. Em fan custom, informe CPU e depois GPU ou um valor único para ambas.

Modo e ventoinhas são salvos separadamente para tomada e bateria. A restauração no login aplica as preferências uma vez e encerra. Para desfazer a inicialização do CLI, use `nitrosense persist disable`. Para reativar as tarefas da Acer desativadas pelo CLI, use `nitrosense startup restore`.
