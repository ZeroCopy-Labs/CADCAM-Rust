// Issuer-only signing code. This file and private keys are never part of the client package.
using System;
using System.Security.Cryptography;

public static class IssuerCrypto
{
    private static RSA Validate(RSA rsa)
    {
        var key = rsa.ExportParameters(false);
        if ((rsa.KeySize != 3072 && rsa.KeySize != 4096)
            || key.Exponent.Length != 3 || key.Exponent[0] != 1
            || key.Exponent[1] != 0 || key.Exponent[2] != 1)
            throw new ArgumentException("需要 RSA 3072/4096 位、指数 65537 的签发身份。");
        return rsa;
    }

    public static RSA OpenManaged(byte[] pkcs8)
    {
        RSA rsa = RSA.Create();
        try
        {
            rsa.ImportPkcs8PrivateKey(pkcs8, out int used);
            if (used != pkcs8.Length)
                throw new ArgumentException("本机签发身份格式无效。");
            return Validate(rsa);
        }
        catch
        {
            rsa.Dispose();
            throw;
        }
    }

    public static RSA OpenLegacy(string encryptedPem, string password)
    {
        RSA rsa = RSA.Create();
        try
        {
            rsa.ImportFromEncryptedPem(encryptedPem, password);
            return Validate(rsa);
        }
        catch
        {
            rsa.Dispose();
            throw;
        }
    }

    public static string PublicKeyId(string publicPem)
    {
        using (RSA rsa = RSA.Create())
        {
            rsa.ImportFromPem(publicPem);
            return Convert.ToHexString(SHA256.HashData(rsa.ExportSubjectPublicKeyInfo())).ToLowerInvariant();
        }
    }

    public static bool Verify(string publicPem, byte[] payload, string signature)
    {
        using (RSA rsa = RSA.Create())
        {
            rsa.ImportFromPem(publicPem);
            return rsa.VerifyData(payload, Convert.FromBase64String(signature),
                HashAlgorithmName.SHA256, RSASignaturePadding.Pss);
        }
    }

    public static string Sign(RSA rsa, byte[] payload)
    {
        byte[] signature = rsa.SignData(payload, HashAlgorithmName.SHA256, RSASignaturePadding.Pss);
        if (!rsa.VerifyData(payload, signature, HashAlgorithmName.SHA256, RSASignaturePadding.Pss))
            throw new CryptographicException("签名自校验失败。");
        return Convert.ToBase64String(signature);
    }
}
