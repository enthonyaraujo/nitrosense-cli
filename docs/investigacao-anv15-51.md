# Independência do NitroSense no ANV15-51

A versão 0.3.0 usa um cliente COM em Rust para WMI/ACPI e a biblioteca NVML do driver NVIDIA. O caminho padrão e a opção de compatibilidade `--wmi` dispensam o SDK e o Node.js. O software Acer permaneceu instalado durante os testes.

## Resultado da migração

- Executável nativo com AASSvc, AcerLightingService e ASMSvc parados e subprocessos ausentes. O comando padrão aplicou desempenho e a NVAPI confirmou +100000 kHz em P0. A repetição retornou `changed=false`. O equilibrado restaurou zero. A restauração de preferências também funcionou nesse ambiente.
- No máximo, medimos 7486 e 7116 RPM. Para a meta de 5000 RPM nas duas ventoinhas, o CLI reportou 4922 e 4770 RPM com 60% em ambas. O automático e os percentuais originais de 49 e 50 foram restaurados.
- O executável alterou e restaurou temporizador, limite de carga e USB. As três releituras finais coincidiram com o estado inicial. O corte ficou em 30%.
- Em uma rodada separada com os serviços restabelecidos, o novo monitor de [notificações de energia do Windows](https://learn.microsoft.com/en-us/windows/win32/api/powersetting/nf-powersetting-powersettingregisternotification) aplicou Eco ao desconectar e equilibrado ao reconectar. O firmware confirmou 0x0600 e 0x0100. O monitor foi encerrado após a validação.
- Os cenários são importados como resumo local na instalação ou na primeira consulta. A TUI e o CLI usam o mesmo caminho para ler temperaturas e controlar o hardware. O instalador foi exercitado em um perfil temporário, incluindo atualização e remoção.

## Validação da instalação 0.3.0

O executável instalado coincidiu com o arquivo de distribuição. O instalador preservou o português, o equilibrado na tomada e a restauração habilitada. O novo atalho aponta para `nitrosense.exe --login`. A execução desse fluxo em terminal elevado restaurou o perfil e iniciou o monitor.

Em um teste adicional com os três serviços da Acer parados, ativamos `performance --wmi` na tomada. A NVAPI confirmou +100000 kHz no núcleo P0. A primeira amostra na bateria ainda mostrou desempenho e +100000 kHz. Na seguinte, cerca de um segundo depois, o firmware indicava equilibrado e a NVAPI indicava zero em todos os estados. Não houve intervenção de recuperação. A ausência de preferências salvas para bateria acionou o retorno ao equilibrado. Os três serviços foram reiniciados após o teste.

## Como reproduzir

Na raiz do projeto, em Windows PowerShell 5.1, execute

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tools\read-anv15-51.ps1
```

A opção de execução vale apenas para o processo. O diagnóstico verifica modelo, BIOS e instância ACPI. O diagnóstico é independente do binário e faz apenas leituras. Se o WMI negar acesso, use um terminal elevado. Para comparar com a versão atual, use `nitrosense rpm`, `nitrosense status --json`, `nitrosense settings` e `nitrosense hardware`. As amostras não são simultâneas.

Ambiente testado em 26/12/2026, com Nitro ANV15-51, BIOS V1.60, NitroSense 5.2.84.0, AcerAgentService 1.2.2111.3 e AcerHardwareService 1.2.2111.5. O pacote predatorservice.inf 1.2.111.4 instala os serviços AASSvc e AcerLightingService separadamente do aplicativo. As três classes em `root\WMI` usam WmiProv e a instância `ACPI\PNP0C14\APGe_0`, atendida pelo driver Microsoft wmiacpi.inf. O identificador da instância é usado diretamente pelo cliente Rust.

## Evidências de leitura

| Função | Consulta e interpretação | Resultado local |
|---|---|---|
| Modos disponíveis | AcerGamingFunction.GetGamingMiscSetting(10), bits a partir de 8 | 0x53, compatível com os códigos 0, 1, 4 e 6 do SDK |
| Perfil ativo | GetGamingMiscSetting(11) | 0x0100, equilibrado, igual ao SDK |
| Comportamento das ventoinhas | GetGamingFanBehavior(9), bits 8–9 para CPU e 14–15 para GPU | 0x4100, automático em ambas |
| Percentuais armazenados | GetGamingFanSpeed(1) e (4), bits 8–15 | 49 e 50, iguais aos campos personalizados do SDK. Não indicam a rotação atual |
| RPM | GetGamingSysInfo(0x201) e (0x601), bits 8–23 | CPU 2712 e GPU 2516. CLI logo depois, 2719 e 2521 |
| Teclado | APGeAction.GetFunction(0x88401), bits 40–47 | 0x1E0000080000, 30 segundos, igual ao SDK |
| Bateria | BatteryControl.GetBatteryHealthControlStatus, função 1 | Limite de 80% ativo |
| USB | APGeAction.GetFunction(4) | Desativado, corte de 30% |
| Alimentação | Windows PowerLineStatus | Online com SDK 1 na tomada, Offline com SDK 0 na bateria |

Os métodos de jogo retornam o status no byte inferior de gmOutput. A consulta de comportamento com máscara zero retornou erro 2. Validar o status antes de extrair dados. A máscara de perfis e os identificadores foram conferidos com o [driver acer-wmi do Linux](https://github.com/torvalds/linux/blob/master/drivers/platform/x86/acer-wmi.c), que usa o mesmo GUID de jogo e ressalva diferenças entre modelos. As temperaturas também responderam, com 56 °C na CPU e 43 °C na GPU em uma amostra.

## Investigação inicial no notebook

Os testes de escrita foram temporários e executados com privilégios administrativos. A cada rodada, confirmamos a parada de AASSvc, AcerLightingService e ASMSvc e a ausência dos processos de agente, hardware, iluminação e monitoramento antes e depois das operações diretas. Os demais serviços do Windows e da Acer permaneceram ativos. Restauramos cada ajuste e reiniciamos os três serviços sem alterar o tipo de inicialização. O script público de diagnóstico continua restrito a leituras.

| Teste | Resultado observado sem os três serviços |
|---|---|
| Tomada | O firmware confirmou silencioso (0), equilibrado (1) e desempenho (4) |
| Bateria a 79% | Windows Offline e SDK battery após retirar o carregador. Tanto o SDK antes da parada quanto o WMI isolado trocaram de equilibrado para Eco (6) e voltaram para equilibrado |
| Máximo | Comportamento 0x8200 na releitura. Pico observado de 7486 RPM na CPU e 7116 na GPU |
| Manual | Comportamento 0xC300. CPU a 70% e GPU a 75%, com 5586 e 5659 RPM na última amostra |
| Automático | Retorno a 0x4100 após cada teste. Percentuais armazenados restaurados em 49 e 50. Temperaturas observadas na rodada de ventoinhas entre 49 e 52 °C na CPU e 39 e 41 °C na GPU |
| Teclado | Tempo de 30 para 0 e de volta a 30 segundos, com brilho em zero nas três leituras |
| USB | Desativado, ativado e desativado. Corte de 30% preservado |
| Bateria | Limite de 80% desativado e reativado. Releitura de 100% e depois 80% |

Os testes de teclado, USB e carga confirmam as configurações reportadas pelo firmware. Não cronometramos a iluminação física, não desligamos o notebook para medir a saída USB e não acompanhamos um ciclo de carga. Os testes dos perfis mediram a troca de estado, sem comparar desempenho sob carga ou consumo.

### Diferença confirmada na RTX 3050

Consultamos os deltas de frequência pelo método [NvAPI_GPU_GetPstates20 da NVIDIA](https://github.com/NVIDIA/nvapi/blob/main/nvapi.h) usando o campo freqDelta_kHz. Na tomada, o SDK mudou o núcleo gráfico em P0 de 0 para +100000 kHz em duas leituras e voltou a zero no equilibrado. A memória permaneceu em zero. Na troca direta com serviços parados, o firmware confirmou o código 4 duas vezes, mas o delta de P0 permaneceu em zero. Não houve escrita direta na NVIDIA. O delta configurado não representa ganho de FPS nem frequência instantânea.

Na primeira reinicialização dos serviços, o serviço já aparecia como ativo quando a conexão do SDK ainda retornava ECONNREFUSED. A leitura posterior funcionou. Ao testar a recuperação, aguardar a disponibilidade efetiva do SDK e repetir somente a leitura.

### Validação da correção pela NVML

Em uma segunda rodada, o executável usou [nvmlDeviceSetClockOffsets](https://docs.nvidia.com/deploy/nvml-api/620/api/group__nvmlDeviceQueries.html) com a [estrutura v1 em MHz](https://docs.nvidia.com/deploy/nvml-api/620/api/structnvmlClockOffset__v1__t.html). O domínio gráfico e o estado P0 têm identificador zero. O valor é absoluto e restrito a 100 ou 0. Não há escrita na memória. As consultas antigas de offset da NVML retornaram erro 3 nesta GPU.

| Ação com serviços parados | Retorno do CLI | Conferência independente pela NVAPI |
|---|---|---|
| Desempenho via WMI e NVML | changed=true | P0 +100000 kHz |
| Repetir desempenho | changed=false | P0 +100000 kHz |
| Voltar ao equilibrado | changed=true | P0 0 kHz |

Os ajustes de memória e os estados P3, P5 e P8 ficaram zerados. Com os serviços ativos, simulamos o firmware em desempenho com P0 zerado. O comando padrão reaplicou o perfil pelo SDK uma vez e a NVAPI confirmou +100000 kHz. O equilibrado restaurou zero.

## Operações identificadas por análise estática

Os endereços abaixo são relativos à base dos executáveis x64 nas versões citadas. Servem para reproduzir a análise. O cliente WMI não precisa deles.

- **Modo.** AcerAgentService em `0x3DB10` encaminha a troca a AcerHardwareService. Em `0xCEE0`, o serviço usa SetGamingMiscSetting com índice 11 e código no byte seguinte. Os códigos do CLI são 0 silencioso, 1 equilibrado, 4 desempenho e 6 econômico. Manter as restrições por fonte de energia.
- **GPU.** Após a operação WMI, o serviço chama gpu_set_oc_level em `0xD160`, condicionado ao suporte detectado. O modo 4 seleciona o nível 2. O arquivo Nitro ANV15-51.ini contém uma seção correspondente à RTX 3050 6 GB local (25AC, subsistema 171E1025), com Extreme=100 e RAM_Extreme=0. Os valores coincidem com os ajustes medidos pela NVAPI nesta máquina. O cliente restringe o ajuste à combinação de GPU e subsistema testada.
- **Ventoinhas.** AcerAgentService monta a máscara de canais em `0x2BFDD` e processa o controle personalizado em `0x3D120`. SetGamingFanBehavior seleciona CPU e GPU pelos bits 0 e 3. O comportamento de cada uma ocupa dois bits a partir de 16 e 22, respectivamente. Os valores de firmware são 1 automático, 2 máximo e 3 manual. O serviço define o comportamento antes de enviar SetGamingFanSpeed aos canais manuais, com identificador no byte inferior e percentual no seguinte. Os IDs de velocidade são 1 e 4. Preservar o piso de 30%, a verificação das duas rotações e o limite de tentativas do CLI.
- **Teclado.** As rotinas em `0x3C3C0` e `0x3DDD0` escolhem entre USB, HID e APGeAction. Nesta máquina, KeyBoardArea=1, EC_HID_Version=0 e BK_Hotkey_Number=132. O seletor de leitura combina 0x80001 com o número da tecla deslocado oito bits. A escrita via SetFunction usa a operação 2 e preserva o brilho dos bits 32–39. Confirmar a variante antes de escrever, inclusive se as chaves OEM desaparecerem. O diagnóstico fixa o seletor testado e só lê.

## Validações pendentes

1. Repetir após inicialização sem o pacote oficial e verificar permissões de usuário comum. A ausência de processos não exclui inicialização prévia do firmware, dados no registro ou componentes instalados.
2. Cronometrar a iluminação, verificar a saída USB com o computador desligado e acompanhar a carga até o limite configurado.
3. Comparar consumo e desempenho sob carga. Validar a retomada após suspensão e hibernação reais.
4. Confirmar o login após reinicialização com a opção de restauração habilitada, incluindo a autorização do Windows.
