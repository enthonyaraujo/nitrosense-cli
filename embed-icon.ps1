param([Parameter(Mandatory)][string]$Executable)
$ErrorActionPreference = 'Stop'
if (!('NitroIcon' -as [type])) {
Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.ComponentModel;
using System.Runtime.InteropServices;
public static class NitroIcon {
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr BeginUpdateResource(string file, bool remove);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool UpdateResource(IntPtr h, IntPtr type, IntPtr id, ushort lang, byte[] data, int size);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool EndUpdateResource(IntPtr h, bool discard);
    static void Put(IntPtr h, int type, int id, byte[] data) {
        if (!UpdateResource(h,(IntPtr)type,(IntPtr)id,0,data,data.Length))
            throw new Win32Exception();
    }
    public static void Embed(string file, byte[] ico) {
        var h = BeginUpdateResource(file,false);
        if(h==IntPtr.Zero) throw new Win32Exception();
        bool discard=true;
        try {
            int count = BitConverter.ToUInt16(ico,4);
            // RT_GROUP_ICON stores resource IDs in place of ICO offsets.
            var group = new byte[6+count*14];
            Array.Copy(ico,group,6);
            for(int i=0; i<count; i++) {
                int src=6+16*i, dst=6+14*i;
                var png=new byte[BitConverter.ToInt32(ico,src+8)];
                Array.Copy(ico,BitConverter.ToInt32(ico,src+12),png,0,png.Length);
                Put(h,3,i+1,png);
                Array.Copy(ico,src,group,dst,12);
                Array.Copy(BitConverter.GetBytes((ushort)(i+1)),0,group,dst+12,2);
            }
            Put(h,14,1,group);
            discard=false;
        } finally {
            if(!EndUpdateResource(h,discard)) throw new Win32Exception();
        }
    }
}
'@
}
[NitroIcon]::Embed((Resolve-Path -LiteralPath $Executable).Path,
    [IO.File]::ReadAllBytes("$PSScriptRoot\assets\nitrosense-cli.ico"))
