# Como o NitroSense seleciona modelos e o que o CLI pode reutilizar

**Conclusão.** Dá para construir um CLI multimodelo com descoberta de interfaces e suporte por recurso. As duas versões analisadas permitem reproduzir a identificação sem instalar a Acer. O controle completo de todos os modelos continua sem comprovação. Só houve teste físico no Nitro ANV15-51 com BIOS V1.60 e GPU NVIDIA 25AC/171E1025.

## O que foi contado

A [matriz por nome de produto](nitrosense-models.csv) cruza três fontes. Cada linha representa um identificador encontrado nos pacotes. Inclui nomes genéricos e possíveis variantes de uma mesma plataforma.

| Fonte | Nomes | O que demonstra |
|---|---:|---|
| Diretórios em `Plugs` de 3.01.3052 | 28 | O instalador tem configuração para esse nome |
| `SupportedModel.txt` de 5.1.385 | 31 | O nome aparece na lista desta versão |
| Arquivos `Nitro *.ini` do serviço de 5.1.385 | 26 | Há dados para seleção de GPU por ID PCI |
| Interseção da lista 5 e arquivos Nitro do serviço | 23 | Há evidência nos dois componentes |

As duas listas de instalação não têm nomes idênticos entre si. Há 59 nomes nelas e 60 no cruzamento total. O nome adicional é Nitro AN16-71. AN515-58 e AN517-55 aparecem na geração 3 e nos dados de GPU da 5, mas faltam na lista de instalação da 5. A lista de instalação da 5 inclui oito sem INI Nitro de mesmo nome neste pacote — AN16-61, AN16S-61, AN18-61, ANV16-72, ANV14-62, ANV16S-71, ANV16S-61 e ANV16S-41. A ausência desse arquivo deixa em aberto se há outra fonte de configuração ou se o ajuste é dispensado.

Na matriz, `v3_plug` marca a pasta, `v3_type` é MachineType, `v3_hw_ini` e `v3_oc_ini` indicam os arquivos HW_Support.ini e NitroSense.ini. Campos legados vazios significam que não há pasta. `v5_list` indica uma linha inteira da lista, `v5_gpu_entries` conta entradas GPUName e `v5_gpu_keys` enumera chaves de núcleo. Zero entradas não implica ausência de GPU. **A matriz não autoriza escritas.**

## Caminho de identificação

### NitroSense 3.01.3052

1. O Setup.exe .NET tem verificações separadas de marca, tipo de máquina, versão do sistema e produto. As rotinas de marca e chassi consultam metadados OEM e têm caminhos WMI, inclusive `Win32_SystemEnclosure.ChassisTypes`.
2. `GetModelName` (método 103) consulta `root\cimv2`, lê `Win32_ComputerSystem.Model` e converte para minúsculas com cultura invariável. A [Microsoft relaciona Model ao Product Name do SMBIOS tipo 1](https://learn.microsoft.com/en-us/windows/win32/cimwin32prov/win32-computersystem#properties).
3. `ModelNameCheck` (131) combina o diretório do instalador, `Plugs` e esse nome. Verifica se a pasta existe. `Main` (127) repete a resolução para copiar dados da pasta específica durante a instalação.
4. As 28 pastas contêm Feature.ini. Há 3 de tipo 0, 18 de tipo 1 e 7 de tipo 2. As 25 de tipo 1 ou 2 têm HW_Support.ini com indicações de ventilação, iluminação e opções. Só as sete de tipo 2 têm NitroSense.ini neste pacote. Os códigos de tipo por si só não descrevem o protocolo de firmware.

O PSSvc.exe 3.1.3052.0 do MSI contém referências a AcerGamingFunction, APGeAction, GetGamingSysInfo, Get/SetGamingMiscSetting, SetGamingFanBehavior e SetGamingFanSpeed. A pesquisa de nomes literais não encontrou GetGamingFanBehavior ou GetGamingFanSpeed nesse executável. Ambos aparecem no serviço moderno. Isso justifica testar leitura de retorno em máquinas antigas antes de habilitar escrita. A análise de strings não prova ausência de um método no firmware.

### NitroSense 5.1.385

1. O Setup.exe é um pacote WiX Burn. No manifesto, `u24` corresponde a WixWPFWizardBA.dll e `u80` a SupportedModel.txt. A rotina `Run` chama `CheckModel` no fluxo normal de instalação e encerra a operação quando a verificação falha.
2. `CheckModel` (método 45) lê o arquivo inteiro, consulta `HKLM\HARDWARE\DESCRIPTION\System\BIOS\SystemProductName`, recusa texto ausente ou vazio e usa `String.IndexOf(String)` no conteúdo. É uma busca de substring. Para o CLI, comparar nomes completos após normalização evita aceitar apenas um prefixo. A rotina examinada não testa a revisão da BIOS. A [Acer documenta falhas quando falta Nitro no nome da BIOS](https://community.acer.com/en/en/kb/articles/11075-error-message-sorry-this-computer-is-not-supported-when-installing-nitrosense-software). Apenas conter a palavra Nitro seria um critério insuficiente.
3. A associação do serviço ao hardware passa por outro mecanismo. PredatorServiceExtension.inf 1.2.108.0 lista seis IDs ACPI x64 com VEN_1025, DEV_165F e diferentes SUBSYS. A extensão adiciona `SWComp_AcerNBAgentServiceDriver`, que corresponde ao ID SWC de PredatorService.inf 1.2.108.1. O ID local termina em `10021025`. Essa associação de dispositivo não descreve quais operações são válidas.
4. AcerHardwareService.exe 1.2.2108.0 consulta Model e SystemFamily de Win32_ComputerSystem. As referências a Model_Name_1st e Model_Name_1st_brand ficam sob SOFTWARE\OEM\AcerAgentService. Há ramificações para Nitro, Predator e outras marcas. No notebook, o WMI e o registro da BIOS indicam Nitro ANV15-51, a família é Acer Nitro V 15 e a placa é Sportage_RTH. Os valores OEM remanescentes coincidem com o modelo e a marca. Eles podem persistir após a desinstalação e ficar desatualizados.
5. O serviço também consulta AcerGamingFunction, trata número de ventoinhas e lê estruturas OEM SMBIOS tipo 172 em rotinas de teclado e alimentação. A rotina de overclock monta um caminho com sufixo .ini, referencia também PredatorSense.ini, percorre OC_GPU/Count e GPUName e procura o hardware correspondente. Lê chaves de núcleo e de RAM separadamente. As referências observadas sustentam uma seleção por camadas. O fluxo completo de precedência entre arquivos, firmware e configurações persistidas não foi exercitado em todos os modelos.

Pontos de conferência no serviço 1.2.2108.0, em RVA x64 — Model em `0x8C5D`, SystemFamily em `0x8F14`, AcerGamingFunction em `0xD679`, teclado em `0x10EE2`, sufixo INI em `0x121FF`, OC_GPU em `0x122B4`, GPUName em `0x12383`, correspondência do HWID em `0x130E0` e ventoinhas em `0x138EC`. As posições mudam entre versões.

## O que muda entre GPUs

Nos 26 arquivos Nitro há 95 entradas e 93 IDs PCI distintos. Dois IDs são compartilhados por AN16-71 e AN17-71. Os 23 nomes também presentes na lista do instalador somam 73 entradas. Os exemplos são valores dos arquivos, sem assumir que o serviço sempre os aplique.

| Produto | DEV / SUBSYS NVIDIA | Chave | Núcleo / RAM |
|---|---|---|---|
| ANV15-51 | 25AC / 171E1025 | Extreme | 100 / 0 |
| ANV15-51 | 25AD ou 28A1 / 171E1025 | Extreme | 100 / 200 |
| ANV15-52 | 25AC / 18541025 | Extreme | 100 / 0 |
| AN16-42 | 2860 / 17321025 | Performance | 50 / 0 |
| AN16-42 | 2860 / 17321025 | Turbo | 100 / 0 |
| ANV16-71 | Todas as quatro entradas | Performance | 0 / 0 |

No ANV15-51 testado, a associação do modo 4 a +100 MHz em P0 e memória inalterada tem [validação independente](investigacao-anv15-51.md). Não se deve converter automaticamente Extreme em Performance em outros modelos. Até para o AN515-58 a tabela mudou de 11 entradas na versão 3 para 10 no pacote moderno.

## Limites atuais do CLI e plano de implementação

| Componente | Suposição na versão 0.3.0 | Condição para ampliar |
|---|---|---|
| [Sessão](../src/hardware/mod.rs) e [WMI](../src/hardware/wmi.rs) | Modelo e BIOS exatos, instância APGe_0 fixa | Separar inventário de autorização, enumerar por classe, conferir assinatura e instância, recusar ambiguidades |
| Perfis | Máscara em GetGamingMiscSetting(10), estado em 11, códigos 0/1/4/6 | Validar significado de cada bit, leitura de volta e restrições de energia por plataforma. Não inferir Turbo |
| Ventoinhas | Máscara 9, canais 1/4, sensores 0x201/0x601, piso 30% | Validar canais, limites, RPM e restauração do automático. Separar telemetria e escrita |
| [GPU](../src/hardware/gpu.rs) | Uma NVIDIA, PCI exato, NVML P0 | Manter lista positiva por modelo, GPU, subsistema e perfil. Não herdar +100 nem escrever na memória. Distinguir aplicação parcial do perfil |
| [Teclado, carga e USB](../src/hardware/settings.rs) | APGeAction, tecla 132 e BatteryControl | Habilitar cada opção separadamente. Tratar HID/USB alternativos e ausência de bateria |
| [Painel](../src/tui.rs), login e [monitor](../src/power.rs) | Modelo e opções conhecidos, preferências salvas | Gerar opções por capacidade e revalidar antes de restaurar, inclusive após troca de BIOS e retomada |

**Ordem recomendada.** Começar com outras BIOS do ANV15-51 e o ANV15-52. Comparar em seguida o ANV15-41, um AN16 com Turbo e um AN515-58 com software legado. São candidatos a teste, sem garantia de compatibilidade. Tratar desktops e famílias ausentes das duas amostras como investigações próprias.

1. Coletar o inventário abaixo. Registrar modelo completo, BIOS, placa, GPU, subsistema, classes, assinaturas e quantidade de instâncias. Divergência de identidade ou acesso negado mantém operações desconhecidas.
2. Para uma plataforma identificada, selecionar apenas consultas já analisadas para aquele protocolo. Conferir os resultados com o aplicativo oficial em um equipamento de referência. A presença de método não valida seus argumentos.
3. Antes de liberar cada comando, testar em hardware real a leitura inicial, aplicação, releitura independente e restauração. Exercitar falha parcial, bateria, tomada, suspensão, login e desconexão durante Desempenho. Registrar resultados por recurso e versão de firmware.
4. Manter o CLI independente. Usar perfis próprios revisados e testes com respostas gravadas sem identificadores pessoais. Não depender da pasta OEM ou dos serviços instalados. A política de escrita deve continuar restrita aos casos verificados.

## Controles experimentais do Nitro V 15

Na versão 0.4.0 o [backend básico](../src/hardware/v15.rs) aceita um subconjunto das operações. O [seletor](../src/hardware/model.rs) dá prioridade ao perfil completo do ANV15-51 V1.60. O ajuste de núcleo P0 em Desempenho é +100 MHz para os 12 pares. A coluna de 0 MHz indica que o CLI não escreve na memória.

| Modelo | SUBSYS NVIDIA | DEV com VRAM 0 MHz | DEV com VRAM +200 MHz | Chave do INI |
|---|---|---|---|---|
| Nitro ANV15-41 | 17581025 | 25AC | 28A0, 28A1, 25AD | Performance |
| Nitro ANV15-42 | 18551025 | 28A1, 25AC | — | Performance |
| Nitro ANV15-51 | 171E1025 | 25AC | 25AD, 28A1 | Extreme |
| Nitro ANV15-52 | 18541025 | 25AC | 25AD, 28A1 | Extreme |

1. A candidatura exige fabricante Acer, nome exato, placa informada, revisão com dois dígitos após V1. ou V2. e placa Sportage_RTH no ANV15-51. Essa regra de formato é uma escolha experimental do CLI. Não existe evidência de validação física para todas essas revisões.
2. O inventário compara os dados CIM e do registro, exige uma NVIDIA com o par PCI correspondente, um ID ACPI 1025/165F com subsistema listado na extensão x64 e uma única instância AcerGamingFunction APGe_0 com as assinaturas esperadas. Em `detect --json`, `v15.metadataMatch` informa essa etapa. Se ela falhar, veja `v15.blockedBy` e `issues`.
3. Antes de alterar o modo ou as ventoinhas, o backend básico consulta a alimentação, a máscara 0x53, o modo atual, o comportamento das duas ventoinhas, os canais 1 e 4, as RPM e as temperaturas. Respostas divergentes bloqueiam a operação. Execute `nitrosense v15-check --json` para repetir apenas as leituras. O campo `controlProfile` identifica o perfil normal da máquina. `basicModes` e `basicFans` se referem apenas ao subconjunto básico.
4. O perfil básico aceita os modos 0, 1, 4 e 6 respeitando a fonte e os comportamentos automático, máximo e manual. Desempenho exige tomada e monitor compatível. Cada alteração passa por releituras do firmware. Em caso de erro, verifique o estado com `status` e `rpm`.
5. O teste local de leitura comparou os dois caminhos no ANV15-51 V1.60. O mesmo modo, a mesma alimentação e o mesmo comportamento das ventoinhas foram observados. As escritas do backend básico foram exercitadas em testes simulados. Faltam validações físicas das demais combinações e dos efeitos após desconexão, suspensão e reinicialização.

### Ajustes de dispositivo no V15

Após a verificação de identidade do V15, cada ajuste exige uma única instância `APGe_0` da classe correspondente e as assinaturas de leitura e escrita esperadas. O [controle de dispositivo](../src/device.rs) consulta as opções separadamente, sem exigir leituras das ventoinhas ou da NVML. O comando `settings` mostra todas as linhas e retorna falha se alguma estiver indisponível. O diagnóstico `v15-check --json` inclui essas linhas em `deviceSettings`.

| Opção | Critério adicional para alterar |
|---|---|
| Limite de 80% | `BatteryControl` deve indicar suporte à função 1 e estado 0 ou 1. Se a calibração for suportada, deve estar inativa. |
| Temporizador de 30 s | O [leitor SMBIOS](../src/hardware/smbios.rs) exige tecla 0x84, tipo 2, função 8 na tabela Acer 170 e uma zona no recurso 8 da tabela 172. A consulta APGeAction 0x88401 deve retornar o identificador 0x80000, brilho de 0 a 100 e tempo de 0 ou 30 s. A escrita 0x88402 conserva o brilho. |
| USB com o notebook desligado | A consulta APGeAction 4 deve indicar 0x0F ou 0x1F. A escrita preserva o corte de 10%, 20% ou 30%. Outros cortes ficam em somente leitura. |

O campo `v15.keyboardLayoutMatch` em `detect --json` registra apenas a correspondência das tabelas. A identificação segue as rotinas de tecla e zona do AcerHardwareService 1.2.2108.1 observado localmente. O CLI não exporta a tabela bruta. Outros layouts e controles via HID ainda não foram validados.

As alterações são conferidas após 0,5 e 3 segundos. No ANV15-51 V1.60, o diagnóstico experimental leu limite de 80%, temporizador de 30 s e USB desativado com corte de 30%. Esta etapa não alterou o hardware. As escritas foram simuladas. Faltam testes nos demais modelos, incluindo o ciclo de carga e a alimentação física da porta USB com o notebook desligado.

### Ventoinhas manuais no V15

O [adaptador V15](../src/hardware/v15.rs) usa o [ajuste por RPM](../src/fan.rs) com o bloqueio de hardware mantido até terminar as duas ventoinhas. A presença de `custom` em `basicFans` indica disponibilidade de leitura para tentar o ajuste. As escritas nos demais modelos ainda exigem confirmação física.

O CLI exige os dois sensores ativos (0x201 e 0x601). Seleciona o comportamento manual dos dois canais com 0xC30009, confere 0xC3 e envia os percentuais à CPU (1) e à GPU (4). O piso de 30% é uma escolha conservadora do CLI. Não há tabela de RPM máximas presumidas por modelo. O ajuste usa as medições individuais, limita cada correção a 20 pontos percentuais e faz até três tentativas, com releituras em 0,5 e 3 segundos.

Se a rotação ficar fora da tolerância de 250 RPM e o firmware confirmar os percentuais, eles permanecem ativos e `withinTolerance` retorna falso. Se houver falha de escrita, queda para zero RPM ou alteração inesperada de modo, alimentação ou percentuais durante o ajuste após uma escrita, o CLI pede o automático nos dois canais e verifica o retorno 0x41. Uma falha de recuperação é informada separadamente. O perfil básico não grava esses valores nas preferências de login.

### Desempenho no V15

No AcerHardwareService.exe local 1.2.2108.1, as leituras de Extreme e Performance alimentam o mesmo campo de núcleo (RVA 0x41C70). As chaves RAM_Extreme e RAM_Performance alimentam 0x41C50. A rotina de nível 2 carrega os dois campos em 0xE292 e 0xE29A, multiplica ambos por 1000 e prepara dois domínios para NVAPI. Os arquivos INI específicos de cada modelo definem qual variante está presente.

O [cliente da GPU](../src/hardware/gpu.rs) usa os domínios gráficos e memória da [NVML](https://github.com/NVIDIA/go-nvml/blob/main/pkg/nvml/nvml.h), com deslocamentos absolutos em MHz no estado P0. A seleção usa modelo e identificação PCI da única NVIDIA. Os limites de cada domínio necessário são conferidos antes da escrita. Cada ajuste é relido. Se falhar entre os domínios, o CLI tenta desfazer os valores gerenciados, preservando valores estranhos ao perfil. Uma falha de recuperação é reportada. Não execute outro controlador em paralelo.

O perfil experimental inicia o monitor ao aplicar um modo ou ajustar as ventoinhas. O monitor tenta zerar os ajustes de GPU gerenciados e sair de Desempenho na bateria, ao retomar ou ao parar o monitor. A falha nessa recuperação interrompe a restauração do evento. Atualize um monitor antigo pelo instalador ou execute `power stop` antes de usar a nova versão.

O campo `performanceTarget` indica a meta do arquivo. `gpuOffsetMHz` e `gpuMemoryOffsetMHz` são leituras. No ANV15-51 com 25AC/171E1025, a leitura em Desempenho retornou 100 e 0. As outras 11 combinações ainda exigem validação física. Os testes com driver simulado verificam limites, repetição, falha parcial, leitura divergente, perda de energia entre escritas e limpeza dos dois domínios.

### Restauração por fonte no V15

O [armazenamento](../src/persist.rs) separa os arquivos de tomada e bateria em `%LOCALAPPDATA%\NitroSense-CLI\preferences\v15\<modelo>\<BIOS>`. O perfil completo mantém seus arquivos originais. Apenas o modo e a ventilação são restaurados. O comando `mode <modo> --wmi` aplica uma vez, sem substituir a preferência.

O [monitor](../src/power.rs) trata mudança de fonte e retomada. O atalho opcional de login usa o mesmo fluxo de `persist apply` e dispensa elevação quando não há preferências. O [controle V15](../src/hardware/v15.rs) repete a identificação, confere a fonte e valida os arquivos antes de aplicar o modo e depois as ventoinhas. Uma preferência ausente deixa o ajuste atual intacto, exceto quando o modo é incompatível com a fonte. Nesse caso, o CLI usa Equilibrado sem gravá-lo. O monitor registra o resultado em `power status`.

Os testes simulam a troca nos dois sentidos, retomada, falha ao limpar a GPU, fonte desconhecida, arquivo inválido, percentuais manuais e interrupção durante uma escrita. Ainda faltam testes físicos de login, suspensão e troca de fonte nas demais variantes.

## Como obter o inventário

Em Windows PowerShell na raiz do repositório, execute

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tools\inventory-nitro.ps1
```

O [script](../tools/inventory-nitro.ps1) lê registro, classes e instâncias CIM. Não invoca métodos do fabricante, não grava preferências e não solicita número de série, UUID ou nome da máquina. Os IDs PCI são truncados no subsistema. Instâncias fora do formato APGe esperado aparecem como `other`. Revise o JSON antes de compartilhá-lo. Se houver erros em `issues`, inclusive por permissões, o inventário é parcial. A ausência de acesso não prova ausência de suporte.

Resultado local sem o aplicativo oficial instalado — 25 métodos em AcerGamingFunction, 2 em APGeAction e 5 em BatteryControl. Cada classe apresentou uma instância `ACPI\PNP0C14\APGe_0`. O [diagnóstico exclusivo do ANV15-51](../tools/read-anv15-51.ps1) confirmou, em leitura separada, máscara 0x53, equilibrado na tomada e as duas ventoinhas em automático. Não executar essa segunda sonda em outros modelos.

## Proveniência e limites

- [Pacote Acer NitroSense 3.01.3052 para AN515-58](https://global-download.acer.com/GDFiles/Application/Nitro%20Sense/Nitro%20Sense_Acer_3.01.3052_20230420_W11x64_A.zip?acerid=638688149888116955&Step1=&Step2=&Step3=NITRO%20AN515-58&OS=ALL&LC=en&BC=ACER&SC=PA_6). ZIP completo. SHA-256 do Setup.exe `0B70C46F0B2BDA365CA9898ADFBBE79E795940B2C3BE34D05B004C7CAC22D2DF`. Windows validou as assinaturas do instalador e do MSI da Acer.
- [Pacote Acer NitroSense 5.1.385 para ANV15-51](https://global-download.acer.com/GDFiles/Application/Nitro%20Sense/Nitro%20Sense_Acer_5.1.385_W11x64_A.zip?acerid=638943810530529952&Step1=&Step2=&Step3=NITRO%20ANV15-51&OS=ALL&LC=en&BC=ACER&SC=PA_6). O download integral expirou. Foram lidos o índice ZIP, o instalador completo, os INF, o serviço de hardware e os 26 INIs Nitro, sem instalar nem executar os binários. O Setup.exe tem assinatura válida de ULIC TEK INC. e SHA-256 `79FF2F3CF3AD07494828099F91A6BEFC2ED55669F3730FE95D2A9C64B39A3718`. SHA-256 de SupportedModel.txt `3B61EEC8959B3FB6CD4E72CA31274B2B037AE0F896B60BFC5C0C5E8EEF8D7BE5`.
- No DriverStore local, PredatorService.inf 1.2.108.3 e AcerHardwareService.exe 1.2.2108.1. Os 26 INIs Nitro coincidem byte a byte com os do pacote 5.1.385. O serviço local tem versão diferente. O histórico anterior com NitroSense 5.2.84.0 valida a máquina local, sem estabelecer a lista de instalação daquela versão.
- Análise estática por metadados e IL em modo de reflexão somente leitura, tabelas MSI, manifesto WiX, referências no código nativo e comparação de configurações. Não houve teste físico em um segundo modelo. Nenhuma lista aqui é um catálogo mundial de versões, variantes regionais, desktops ou SKUs compatíveis.
